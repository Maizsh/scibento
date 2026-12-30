use super::*;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::io::Write;

pub(super) const LIMIT: u64 = 4 * 1024 * 1024;

fn revision(text: &str) -> String {
    hex::encode(Sha256::digest(text.as_bytes()))
}

pub(super) fn live_text(path: &Path) -> Result<String> {
    if !path.is_file() || !index::text(path) {
        return Err("请选择程序项目中的具体文本文件".into());
    }
    let mut text = String::new();
    fs::File::open(path)?
        .take(LIMIT + 1)
        .read_to_string(&mut text)?;
    if text.len() as u64 > LIMIT || text.contains('\0') {
        return Err("仅支持不超过 4 MiB 的 UTF-8 文本".into());
    }
    Ok(text)
}

pub(super) fn page(text: &str, offset: i64) -> Value {
    let part: String = text.chars().skip(offset as usize).take(12000).collect();
    json!({"revision":revision(text),"offset":offset,"text":part})
}

#[derive(Deserialize)]
struct Edit {
    id: String,
    revision: String,
    old_text: String,
    new_text: String,
}

// A persistent MCP process may serve multiple turns with different permissions.
pub(super) fn access(db: &Connection, session: &str) -> Result<(String, String, String, String)> {
    let (run, mode, root, project): (String,String,String,String) = db.query_row(
        "SELECT r.id,w.mode,p.root,p.id FROM resource_write_access w
         JOIN research_runs r ON r.id=w.run AND r.workspace=w.workspace
         JOIN sessions s ON s.workspace=r.workspace AND s.project=r.project
         JOIN projects p ON p.id=r.project WHERE w.workspace=? AND p.archived=0 AND r.status='running'",
        [session],|r| Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?)))
        .optional()?.ok_or("没有正在运行的科研任务")?;
    if !matches!(mode.as_str(), "ask" | "write") {
        return Err("当前权限不允许修改原件".into());
    }
    Ok((run, mode, root, project))
}

fn target(db: &Connection, session: &str, id: &str) -> Result<(String, String, PathBuf)> {
    let (run, mode, root, project) = access(db, session)?;
    let path = resolve(db, id)?;
    if !path.starts_with(&root)
        || !db
            .prepare(
                "SELECT 1 FROM inventory WHERE project=? AND path=? AND id<>'' AND
         (id=? OR EXISTS(SELECT 1 FROM assets WHERE id=? AND path=inventory.path AND present=1))",
            )?
            .exists(params![project, path.to_str(), id, id])?
    {
        return Err("只能修改当前项目文件夹内已索引的文件".into());
    }
    Ok((run, mode, path))
}

pub(super) fn edit(
    db: &Connection,
    session: &str,
    args: &Value,
    confirm: impl FnOnce(&str) -> Result<bool>,
) -> Result<Value> {
    let e: Edit = serde_json::from_value(args.clone())?;
    let target_info = target(db, session, &e.id)?;
    let (_, mode, path) = &target_info;
    let text = live_text(path)?;
    if revision(&text) != e.revision {
        return Err("原件已变化，请重新 read_resource".into());
    }
    if e.old_text == e.new_text || e.new_text.contains('\0') || e.new_text.len() as u64 > LIMIT {
        return Err("替换内容无效".into());
    }
    if !text.is_empty()
        && (e.old_text.is_empty()
            || !text.contains(&e.old_text)
            || text.find(&e.old_text) != text.rfind(&e.old_text))
    {
        return Err("old_text 必须在原文件中唯一匹配，请提供更多上下文".into());
    }
    if text.is_empty() && !e.old_text.is_empty() {
        return Err("原文件为空".into());
    }
    let updated = text.replacen(&e.old_text, &e.new_text, 1);
    if updated.len() as u64 > LIMIT {
        return Err("修改后文件超过 4 MiB".into());
    }
    let preview = |s: &str| {
        let mut v: String = s.chars().take(240).collect();
        if v.len() < s.len() {
            v.push('…');
        }
        v
    };
    if mode == "ask"
        && !confirm(&format!(
            "修改原文件 {}\n原文：{}\n替换为：{}",
            path.display(),
            preview(&e.old_text),
            preview(&e.new_text)
        ))?
    {
        return Err("未批准修改原件".into());
    }
    let tx = rusqlite::Transaction::new_unchecked(db, rusqlite::TransactionBehavior::Immediate)?;
    if target(&tx, session, &e.id)? != target_info {
        return Err("任务或权限已改变".into());
    }
    let permissions = path.metadata()?.permissions();
    if permissions.readonly() {
        return Err("原文件只读".into());
    }
    let temp = path.with_file_name(format!(".scibento-{}", uid()));
    let mut file = fs::File::create_new(&temp)?;
    let result = (|| -> Result<()> {
        file.set_permissions(permissions)?;
        file.write_all(updated.as_bytes())?;
        file.sync_all()?;
        let stamp = file
            .metadata()?
            .modified()?
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos() as i64;
        let values = params![updated.len() as i64, stamp, path.to_str()];
        tx.execute("UPDATE inventory SET size=?,stamp=? WHERE path=?", values)?;
        if let Some(row) = tx
            .query_row(
                "UPDATE assets SET size=?,modified=? WHERE path=? AND present=1 RETURNING rowid",
                values,
                |r| r.get(0),
            )
            .optional()?
        {
            let bytes = updated.as_bytes();
            index::body(
                &tx,
                row,
                &String::from_utf8_lossy(&bytes[..bytes.len().min(256 * 1024)]),
            )?;
        }
        drop(file);
        if path.canonicalize()? != *path || live_text(path)? != text {
            return Err("原件已变化，请重新读取".into());
        }
        fs::rename(&temp, path)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result?;
    tx.commit()?;
    Ok(json!({"id":e.id,"revision":revision(&updated),"bytes":updated.len(),"updated":true}))
}
