// The model edits a disposable copy. Only a reviewed, conflict-checked change set
// may write to the live paper. Keep both sides for undo and interrupted commits.
use super::*;
use walkdir::{DirEntry, WalkDir};

fn err(e: impl std::fmt::Display) -> BridgeError {
    BridgeError::new("paper_review", e.to_string())
}
type Files = BTreeMap<String, String>;
type ResultOf<T> = Result<T, BridgeError>;

pub(super) fn included(e: &DirEntry) -> bool {
    if e.depth() == 0 {
        return true;
    }
    let name = e.file_name().to_string_lossy();
    !name.starts_with('.') && !matches!(&*name, "node_modules" | "target" | "__pycache__" | "venv")
}
fn digest(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}
fn collect(root: &Path, copy: Option<&Path>) -> ResultOf<Files> {
    let mut files = Files::new();
    let mut total = 0;
    if root.canonicalize().map_err(err)? != root {
        return Err(err("目录已改变"));
    }
    for e in WalkDir::new(root).into_iter().filter_entry(included) {
        let e = e.map_err(err)?;
        if !e.file_type().is_file() {
            continue;
        }
        let rel = e.path().strip_prefix(root).map_err(err)?;
        if rel == Path::new("project.json") || !is_importable_extension(rel) {
            continue;
        }
        let path = wire_path(rel);
        if validate_user_relative_path(&path)? != rel
            || e.path().canonicalize().map_err(err)? != e.path()
        {
            return Err(err("工程文件路径异常"));
        }
        let len = e.metadata().map_err(err)?.len();
        total += len;
        if total > MAX_ARCHIVE_BYTES || len > MAX_ASSET_BYTES || files.len() >= MAX_ARCHIVE_ENTRIES
        {
            return Err(err(
                "论文工作副本超过 200 MB、单文件 100 MB 或 2000 文件上限",
            ));
        }
        let bytes = fs::read(e.path()).map_err(err)?;
        files.insert(path, digest(&bytes));
        if let Some(dest) = copy {
            let target = dest.join(rel);
            fs::create_dir_all(target.parent().unwrap()).map_err(err)?;
            fs::write(target, bytes).map_err(err)?;
        }
    }
    Ok(files)
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Change {
    path: String,
    before: Option<String>,
    after: Option<String>,
}
#[derive(Serialize, Deserialize, Clone)]
pub struct Review {
    id: String,
    time: u64,
    state: String,
    files: Vec<Change>,
}
fn home(m: &LatexManager, id: &str) -> ResultOf<PathBuf> {
    m.load_meta(id)?;
    Ok(m.projects_dir
        .parent()
        .unwrap()
        .join("paper_reviews")
        .join(id))
}
fn store(dir: &Path, r: &Review) -> ResultOf<()> {
    safety::atomic(
        &dir.join(format!("{}.json", r.id)),
        &serde_json::to_vec(r).map_err(err)?,
    )
}
fn load(dir: &Path, id: &str) -> ResultOf<Review> {
    validate_project_id(id)?;
    let r: Review = serde_json::from_slice(&fs::read(dir.join(format!("{id}.json"))).map_err(err)?)
        .map_err(err)?;
    if r.id != id {
        return Err(err("记录无效"));
    }
    Ok(r)
}
fn blob(dir: &Path, hash: &str) -> ResultOf<Vec<u8>> {
    if hash.len() != 64 || !hash.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err(err("版本数据无效"));
    }
    let bytes = fs::read(dir.join(hash)).map_err(err)?;
    if digest(&bytes) != hash {
        return Err(err("版本数据损坏"));
    }
    Ok(bytes)
}
pub struct Draft {
    work: PathBuf,
    base: PathBuf,
    dir: PathBuf,
    before: Files,
}
impl Drop for Draft {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.work);
        let _ = fs::remove_dir_all(&self.base);
    }
}
impl Draft {
    pub fn prepare(m: &LatexManager, id: &str, req: &mut RunTurnRequest) -> ResultOf<Self> {
        let _guard = m.registration.lock().unwrap_or_else(|e| e.into_inner());
        let meta = m.load_meta(id)?;
        let root = m.project_dir_for_meta(&meta)?.canonicalize().map_err(err)?;
        let session = req.workspace_id.as_deref().ok_or_else(|| err("缺少会话"))?;
        validate_project_id(session)?;
        let dir = home(m, id)?;
        let parent = m.projects_dir.parent().unwrap().join("paper_work");
        fs::create_dir_all(&parent).map_err(err)?;
        let parent = parent.canonicalize().map_err(err)?;
        if parent.starts_with(&root) || root.parent().is_none() {
            return Err(err("请选用独立的论文工程目录"));
        }
        let mut work = parent.join(session);
        if work.try_exists().map_err(err)? {
            work = parent.join(Uuid::new_v4().to_string())
        }
        fs::create_dir(&work).map_err(err)?;
        let base = parent.join(Uuid::new_v4().to_string());
        let mut draft = Self {
            work,
            base,
            dir,
            before: Files::new(),
        };
        fs::create_dir(&draft.base).map_err(err)?;
        draft.before = collect(&root, Some(&draft.base))?;
        if !draft.before.contains_key(&meta.main_file) {
            return Err(err("工作副本中未找到主文件"));
        }
        collect(&draft.base, Some(&draft.work))?;
        req.project_path = Some(path_to_string(&draft.work)?);
        req.prompt = format!(
            "当前目录是论文工作副本，入口 {}。请仅在副本中处理论文，修改由用户审阅后写回。附件相对路径以 {} 为基准，附件仅作参考。\n{}",
            meta.main_file,
            m.projects_dir
                .parent()
                .unwrap()
                .join("workspaces")
                .join(session)
                .display(),
            req.prompt
        );
        Ok(draft)
    }
    pub fn finish(self) -> ResultOf<Option<Review>> {
        let after = collect(&self.work, None)?;
        let mut files = Vec::new();
        for path in self
            .before
            .keys()
            .chain(after.keys())
            .collect::<std::collections::BTreeSet<_>>()
        {
            let before = self.before.get(path).cloned();
            let next = after.get(path).cloned();
            if before == next {
                continue;
            }
            fs::create_dir_all(&self.dir).map_err(err)?;
            for (side, hash) in [(&self.base, &before), (&self.work, &next)] {
                if let Some(h) = hash {
                    let data = fs::read(side.join(path)).map_err(err)?;
                    if digest(&data) != *h {
                        return Err(err("副本内容已改变"));
                    }
                    safety::atomic(&self.dir.join(h), &data)?;
                }
            }
            files.push(Change {
                path: path.clone(),
                before,
                after: next,
            });
        }
        if files.is_empty() {
            return Ok(None);
        }
        let r = Review {
            id: Uuid::new_v4().simple().to_string(),
            time: now_millis(),
            state: "pending".into(),
            files,
        };
        store(&self.dir, &r)?;
        Ok(Some(r))
    }
}

fn current(root: &Path, path: &str) -> ResultOf<(PathBuf, Option<String>)> {
    let rel = validate_user_relative_path(path)?;
    if !is_importable_extension(&rel)
        || wire_path(&rel) != path
        || rel
            .components()
            .any(|c| c.as_os_str().to_string_lossy().starts_with('.'))
    {
        return Err(err("不支持的修改路径"));
    }
    let mut target = root.to_owned();
    for part in rel.components() {
        target.push(part);
        match target.symlink_metadata() {
            Ok(meta) if meta.is_symlink() || target.canonicalize().map_err(err)? != target => {
                return Err(err("目标路径已改变"));
            }
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(err(e)),
            _ => (),
        }
    }
    let hash = if target.try_exists().map_err(err)? {
        Some(digest(&fs::read(&target).map_err(err)?))
    } else {
        None
    };
    Ok((target, hash))
}
fn write_side(dir: &Path, target: &Path, hash: &Option<String>) -> ResultOf<()> {
    match hash {
        Some(h) => {
            let bytes = blob(dir, h)?;
            fs::create_dir_all(target.parent().unwrap()).map_err(err)?;
            safety::atomic(target, &bytes)
        }
        None => fs::remove_file(target).map_err(err),
    }
}
fn commit(m: &LatexManager, id: &str, rid: &str, action: &str) -> ResultOf<Review> {
    let _guard = m.registration.lock().unwrap_or_else(|e| e.into_inner());
    let dir = home(m, id)?;
    let mut r = load(&dir, rid)?;
    if action == "discard" && r.state == "pending" {
        r.state = "discarded".into();
        store(&dir, &r)?;
        return Ok(r);
    }
    let undo = match (action, r.state.as_str()) {
        ("apply", "pending" | "undone") => false,
        ("undo", "applied") => true,
        ("recover", "applying") => true,
        ("recover", "undoing") => false,
        _ => return Err(err("版本状态已改变，请重新打开")),
    };
    let root = m.project_dir(id)?.canonicalize().map_err(err)?;
    let mut ops = Vec::new();
    for c in &r.files {
        let (target, hash) = current(&root, &c.path)?;
        let (from, to) = if undo {
            (&c.after, &c.before)
        } else {
            (&c.before, &c.after)
        };
        if action == "recover" && hash == *to {
            continue;
        }
        if hash != *from {
            return Err(err(format!(
                "{} 已另行修改，未覆盖。请先核对差异。",
                c.path
            )));
        }
        if to.is_none() {
            m.protect_other_entries(id, &target)?;
            if m.load_meta(id)?.main_file == c.path {
                return Err(err("不能删除论文主文件"));
            }
        }
        for h in [from, to].into_iter().flatten() {
            blob(&dir, h)?;
        }
        ops.push((c.path.clone(), target, from.clone(), to.clone()));
    }
    let old = r.state.clone();
    if action != "recover" {
        r.state = if undo { "undoing" } else { "applying" }.into();
        store(&dir, &r)?;
    }
    for (i, (path, target, from, to)) in ops.iter().enumerate() {
        let write = || {
            if current(&root, path)?.1 != *from {
                return Err(err("原稿已修改"));
            }
            write_side(&dir, target, to)
        };
        if let Err(e) = write() {
            for (p, t, f, v) in ops[..i].iter().rev() {
                if current(&root, p)?.1 != *v {
                    return Err(err("检测到并发修改，请从版本历史恢复"));
                }
                write_side(&dir, t, f)?;
            }
            r.state = old;
            store(&dir, &r)?;
            return Err(e);
        }
    }
    r.state = if undo { "undone" } else { "applied" }.into();
    store(&dir, &r)?;
    Ok(r)
}
#[tauri::command]
pub fn paper_reviews(
    manager: State<'_, Arc<LatexManager>>,
    project_id: String,
) -> Result<Vec<Review>, BridgeError> {
    let dir = home(&manager, &project_id)?;
    let mut out = vec![];
    if dir.exists() {
        for entry in fs::read_dir(&dir).map_err(err)? {
            let p = entry.map_err(err)?.path();
            if has_extension(&p, "json") {
                let r = load(&dir, &p.file_stem().unwrap().to_string_lossy())?;
                if r.state != "discarded" {
                    out.push(r)
                }
            }
        }
    }
    out.sort_by_key(|r| std::cmp::Reverse(r.time));
    Ok(out)
}
#[tauri::command]
pub fn paper_diff(
    manager: State<'_, Arc<LatexManager>>,
    project_id: String,
    id: String,
    path: String,
) -> Result<Value, BridgeError> {
    let dir = home(&manager, &project_id)?;
    let review = load(&dir, &id)?;
    let file = review
        .files
        .iter()
        .find(|f| f.path == path)
        .ok_or_else(|| err("没有此文件"))?;
    let read = |hash: &Option<String>| -> ResultOf<String> {
        let Some(h) = hash else {
            return Ok(String::new());
        };
        let data = blob(&dir, h)?;
        if data.len() <= MAX_TEXT_FILE_BYTES as usize
            && !data.contains(&0)
            && let Ok(s) = std::str::from_utf8(&data)
        {
            return Ok(s.to_string());
        }
        Ok(format!(
            "二进制或大型文件 · {} 字节 · {}",
            data.len(),
            &h[..10]
        ))
    };
    Ok(json!([read(&file.before)?, read(&file.after)?]))
}
#[tauri::command]
pub async fn change_paper_review(
    manager: State<'_, Arc<LatexManager>>,
    project_id: String,
    id: String,
    action: String,
) -> Result<Review, BridgeError> {
    let m = manager.inner().clone();
    tauri::async_runtime::spawn_blocking(move || commit(&m, &project_id, &id, &action))
        .await
        .map_err(err)?
}

// Compile fixes already have a UI confirmation, but use the same durable undo log.
pub(super) fn apply_fix(
    m: &LatexManager,
    id: &str,
    edits: Vec<(String, Vec<u8>, String)>,
) -> ResultOf<()> {
    let dir = home(m, id)?;
    fs::create_dir_all(&dir).map_err(err)?;
    let mut files = Vec::new();
    for (path, source, next) in edits {
        if next.len() as u64 > MAX_TEXT_FILE_BYTES {
            return Err(err("修改后文本超过 5 MB"));
        }
        let before = digest(&source);
        let after = digest(next.as_bytes());
        if before == after {
            continue;
        }
        safety::atomic(&dir.join(&before), &source)?;
        safety::atomic(&dir.join(&after), next.as_bytes())?;
        files.push(Change {
            path,
            before: Some(before),
            after: Some(after),
        });
    }
    if files.is_empty() {
        return Ok(());
    }
    let r = Review {
        id: Uuid::new_v4().simple().to_string(),
        time: now_millis(),
        state: "pending".into(),
        files,
    };
    store(&dir, &r)?;
    commit(m, id, &r.id, "apply")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn review_detects_conflict_and_undo_preserves_unrelated_edits() {
        let tmp = std::env::temp_dir()
            .canonicalize()
            .unwrap()
            .join(Uuid::new_v4().to_string());
        let m = LatexManager::new(&tmp).unwrap();
        let id = m
            .create_project_internal("paper", "en_article", None)
            .unwrap()
            .id;
        let root = m.project_dir(&id).unwrap();
        let main = root.join("main.tex");
        let old = fs::read(&main).unwrap();
        let bib = root.join("references.bib");
        let original = fs::read(&bib).unwrap();
        let mut req: RunTurnRequest =
            serde_json::from_value(json!({"workspaceId":"session-test","prompt":"test"})).unwrap();
        let draft = Draft::prepare(&m, &id, &mut req).unwrap();
        fs::write(draft.work.join("main.tex"), "new").unwrap();
        fs::remove_file(draft.work.join("references.bib")).unwrap();
        fs::write(draft.work.join("new.csv"), "a,b").unwrap();
        let r = draft.finish().unwrap().unwrap();
        assert_eq!(r.files.len(), 3);
        fs::write(&bib, "external").unwrap();
        assert!(commit(&m, &id, &r.id, "apply").is_err());
        assert_eq!(fs::read(&main).unwrap(), old);
        assert!(!root.join("new.csv").exists());
        fs::write(&bib, &original).unwrap();
        commit(&m, &id, &r.id, "apply").unwrap();
        assert!(!bib.exists());
        assert!(root.join("new.csv").exists());
        fs::write(root.join("notes.txt"), "mine").unwrap();
        commit(&m, &id, &r.id, "undo").unwrap();
        assert_eq!(fs::read(&main).unwrap(), old);
        assert_eq!(fs::read(&bib).unwrap(), original);
        assert!(!root.join("new.csv").exists());
        assert!(root.join("notes.txt").exists());
        let mut interrupted = r.clone();
        interrupted.state = "applying".into();
        store(&home(&m, &id).unwrap(), &interrupted).unwrap();
        fs::write(&main, "new").unwrap();
        commit(&m, &id, &r.id, "recover").unwrap();
        assert_eq!(fs::read(&main).unwrap(), old);
        fs::remove_dir_all(tmp).unwrap();
    }
}
