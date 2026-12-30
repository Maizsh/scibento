// Project metadata operations share the same history stack as manual curation.
use super::*;
use serde_json::{Value, json};

fn rows(db: &Connection, project: &str, parent: &str) -> Result<Vec<String>> {
    Ok(db
        .prepare("SELECT child FROM program_members WHERE project=? AND parent=? ORDER BY child")?
        .query_map(params![project, parent], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?)
}
pub(super) fn snapshot(db: &Connection, project: &str, kind: &str, key: &str) -> Result<Value> {
    let data=match kind{
 "members"=>json!(rows(db,project,key)?),
 "project"=>db.query_row("SELECT name,description FROM projects WHERE id=? AND archived=0",[project],|r|Ok(json!([r.get::<_,String>(0)?,r.get::<_,String>(1)?])))?,
 "archive"=>json!(db.query_row("SELECT archived FROM artifacts a WHERE a.id=? AND EXISTS(SELECT 1 FROM artifact_versions v JOIN research_runs r ON r.id=v.run WHERE v.artifact=a.id AND r.project=?)",params![key,project],|r|r.get::<_,bool>(0)).optional()?.ok_or("未找到本项目的成果")?),
 _=>return Err("不支持的历史记录".into())
 };
    Ok(json!({"kind":kind,"key":key,"data":data}))
}
pub(super) fn record(db: &Connection, id: &str, prior: Value, label: &str) -> Result<()> {
    let after = snapshot(
        db,
        id,
        prior["kind"].as_str().unwrap(),
        prior["key"].as_str().unwrap(),
    )?;
    if prior != after {
        db.execute(
            "INSERT INTO edits(project,before,after,label) VALUES(?,?,?,?)",
            params![id, prior.to_string(), after.to_string(), label],
        )?;
    }
    Ok(())
}
pub(super) fn undo(db: &Connection, id: &str, before: &Value, after: &str) -> Result<()> {
    let kind = before["kind"].as_str().ok_or("历史记录损坏")?;
    let key = before["key"].as_str().ok_or("历史记录损坏")?;
    if snapshot(db, id, kind, key)? != serde_json::from_str::<Value>(after)? {
        return Err("该条目已被其他操作修改，无法安全撤销".into());
    }
    let data = &before["data"];
    match kind {
        "members" => {
            db.execute(
                "DELETE FROM program_members WHERE project=? AND parent=?",
                params![id, key],
            )?;
            for child in data.as_array().ok_or("成员记录损坏")? {
                db.execute(
                    "INSERT INTO program_members VALUES(?,?,?)",
                    params![id, key, child.as_str().ok_or("无效成员")?],
                )?;
            }
        }
        "project" => {
            db.execute(
                "UPDATE projects SET name=?,description=? WHERE id=?",
                params![data[0].as_str(), data[1].as_str(), id],
            )?;
        }
        "archive" => {
            db.execute(
                "UPDATE artifacts SET archived=? WHERE id=?",
                params![data.as_bool(), key],
            )?;
        }
        _ => return Err("无法撤销".into()),
    }
    Ok(())
}
pub(super) fn mutate(
    db: &Connection,
    session: &str,
    args: &Value,
    confirm: impl FnOnce(&str) -> Result<bool>,
) -> Result<Value> {
    let access = resource_edit::access(db, session)?;
    let id = &access.3;
    let action = args["action"].as_str().ok_or("缺少操作")?;
    let rel = args["rel"].as_str().unwrap_or("");
    let key = args["artifact"].as_str().unwrap_or("");
    let label = match action {
        "undo" => db
            .query_row(
                "SELECT label FROM edits WHERE project=? ORDER BY rowid DESC LIMIT 1",
                [id],
                |r| r.get::<_, String>(0),
            )
            .optional()?
            .ok_or("暂无可撤销操作")?,
        "project" => format!("{} {}", args["name"], args["description"]),
        "archive" | "unarchive" => key.to_string(),
        "include" | "exclude" | "group" | "ignore" | "restore" | "describe" | "relate" => {
            rel.to_string()
        }
        _ => return Err("不支持的操作".into()),
    };
    let last = || {
        db.query_row("SELECT max(rowid) FROM edits WHERE project=?", [id], |r| {
            r.get::<_, Option<i64>>(0)
        })
    };
    let revision = last()?;
    if access.1 == "ask"
        && !confirm(&format!(
            "修改当前项目的库内记录（不改原件） {action} · {label}\n{}",
            args
        ))?
    {
        return Err("未批准".into());
    }
    let tx = rusqlite::Transaction::new_unchecked(db, rusqlite::TransactionBehavior::Immediate)?;
    if access != resource_edit::access(&tx, session)? || last()? != revision {
        return Err("项目或任务已变化，请重试".into());
    }
    match action {
        "project" => {
            let old = snapshot(&tx, id, "project", "")?;
            let name = args["name"]
                .as_str()
                .or(old["data"][0].as_str())
                .unwrap_or("")
                .trim();
            let description = args["description"]
                .as_str()
                .or(old["data"][1].as_str())
                .unwrap_or("");
            if name.is_empty() || name.len() > 256 || description.len() > 4096 {
                return Err("项目名称或说明无效".into());
            }
            tx.execute(
                "UPDATE projects SET name=?,description=? WHERE id=?",
                params![name, description, id],
            )?;
            record(&tx, id, old, "修改项目信息")?;
        }
        "archive" | "unarchive" => {
            let old = snapshot(&tx, id, "archive", key)?;
            tx.execute(
                "UPDATE artifacts SET archived=? WHERE id=?",
                params![action == "archive", key],
            )?;
            record(
                &tx,
                id,
                old,
                if action == "archive" {
                    "归档成果"
                } else {
                    "恢复成果"
                },
            )?;
        }
        _ => organize::change_in(&tx, id, action, args)?,
    }
    tx.commit()?;
    Ok(json!({"action":action,"status":"已写入项目记录","files_changed":false}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::{ApprovalPolicy, PermissionMode, RunTurnRequest, RunningTurns};
    #[test]
    fn scoped_program_metadata_and_versions_follow_project_permissions() -> Result<()> {
        let base = std::env::temp_dir().canonicalize()?.join(uid());
        let home = base.join("home");
        fs::create_dir_all(&home)?;
        let lib = Library::open(&home)?;
        let project = lib.save(
            Project {
                id: String::new(),
                root: base.to_string_lossy().into(),
                name: "demo".into(),
                description: String::new(),
                archived: false,
            },
            true,
        )?;
        let root = base.join("demo/code");
        fs::create_dir(&root)?;
        for (file, text) in [
            ("requirements.txt", ""),
            ("plot.py", "print(13)"),
            ("input.csv", "x\n13"),
        ] {
            fs::write(root.join(file), text)?;
        }
        lib.scan()?;
        let db = lib.db()?;
        let bundle = catalog(&db, "", Some(&project))?
            .assets
            .into_iter()
            .find(|a| a.origin == "bundle")
            .unwrap()
            .id;
        let turns = RunningTurns::default();
        let session = "session-e2e";
        let request = || {
            serde_json::from_value::<RunTurnRequest>(
                json!({"workspaceId":session,"prompt":"plot","permissionMode":"workspace"}),
            )
        };
        let mut req = request()?;
        let (_reg, control) = turns.register(uid(), ApprovalPolicy::OnRequest)?;
        req.control = Some(control);
        prepare_scoped(
            &lib,
            &mut req,
            &project,
            false,
            &[],
            &[],
            Some(&bundle),
            Some(&json!({"page":"资源","asset":bundle})),
        )?;
        assert_eq!(req.project_path.as_deref(), root.to_str());
        assert!(req.prompt.contains("relativePath"));
        assert!(
            prepare_scoped(&lib, &mut request()?, &project, false, &[], &[], None, None).is_err()
        );
        let task = artifacts::begin(&lib, &mut req, &project, "plot", vec![], None, false)?;
        let action = |args: Value| mutate(&db, session, &args, |_| Ok(true));
        assert!(
            mutate(
                &db,
                session,
                &json!({"action":"project","name":"changed"}),
                |_| Ok(false)
            )
            .is_err()
        );
        assert!(action(json!({"action":"include","rel":"../secret"})).is_err());
        action(json!({"action":"project","name":"changed"}))?;
        assert_eq!(projects(&db)?[0].name, "changed");
        action(json!({"action":"undo"}))?;
        assert_eq!(projects(&db)?[0].name, "demo");
        action(json!({"action":"include","rel":"code/plot.py"}))?;
        action(json!({"action":"describe","rel":"code/plot.py","tags":"绘图"}))?;
        action(json!({"action":"relate","rel":"code/plot.py","target":"code/input.csv"}))?;
        lib.scan()?;
        assert_eq!(
            catalog(&db, "绘图", Some(&project))?.assets[0].suggested_tags,
            "绘图"
        );
        assert!(artifacts::register(&db, session, &json!({"outputs":["input.csv"]})).is_err());
        fs::write(root.join("figure.svg"), "<svg/>")?;
        fs::write(root.join("plot.py"), "print(12345)")?;
        artifacts::register(
            &db,
            session,
            &json!({"inputs":["input.csv"],"outputs":["plot.py","figure.svg"],"scripts":["plot.py"]}),
        )?;
        assert_eq!(artifacts::finish(&lib, &task, "completed", &json!([]))?, 1);
        let (id, files): (String, String) =
            db.query_row("SELECT artifact,files FROM artifact_versions", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })?;
        assert!(
            serde_json::from_str::<Vec<Value>>(&files)?
                .iter()
                .any(|v| v["path"] == "plot.py" && v["role"] == "scripts")
        );
        assert!(action(json!({"action":"undo"})).is_err());
        let task = artifacts::begin(&lib, &mut req, &project, "archive", vec![], None, false)?;
        action(json!({"action":"archive","artifact":id}))?;
        assert_eq!(snapshot(&db, &project, "archive", &id)?["data"], true);
        action(json!({"action":"undo"}))?;
        assert_eq!(snapshot(&db, &project, "archive", &id)?["data"], false);
        artifacts::finish(&lib, &task, "completed", &json!([]))?;
        req.permission_mode = PermissionMode::ReadOnly;
        let task = artifacts::begin(&lib, &mut req, &project, "read", vec![], None, false)?;
        assert!(action(json!({"action":"undo"})).is_err());
        artifacts::finish(&lib, &task, "completed", &json!([]))?;
        drop(db);
        fs::remove_dir_all(base)?;
        Ok(())
    }
}
