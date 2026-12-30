use super::*;
use crate::agent::RunTurnRequest;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashSet},
    io::Write,
};
use walkdir::WalkDir;
use zip::{ZipWriter, write::SimpleFileOptions};

#[derive(Clone, Serialize, Deserialize, Debug)]
struct FileRecord {
    path: String,
    hash: String,
    #[serde(skip)]
    modified: Option<std::time::SystemTime>,
    size: u64,
    role: String,
    source: Option<String>,
    #[serde(default)]
    original: Option<String>,
    saved: bool,
    #[serde(default)]
    changed: bool,
}
type Files = BTreeMap<String, FileRecord>;
pub struct Task {
    pub id: String,
    workspace: String,
    root: PathBuf,
    before: Files,
    project_dir: bool,
    inputs: Files,
    base: Option<Version>,
}
#[derive(Serialize, Deserialize, Clone)]
pub struct Version {
    #[serde(default)]
    output_root: Option<String>,
    id: String,
    artifact: String,
    run: String,
    version: i64,
    title: String,
    kind: String,
    files: Vec<FileRecord>,
    details: Value,
    parent: Option<String>,
    project: String,
    workspace: String,
    started: i64,
    archived: bool,
}
fn object(lib: &Library, hash: &str) -> Result<PathBuf> {
    if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("文件指纹无效".into());
    }
    Ok(lib.home.join("objects").join(&hash[..2]).join(hash))
}
fn digest(path: &Path) -> Result<String> {
    let mut hasher = Sha256::new();
    let mut file = fs::File::open(path)?;
    let mut buf = vec![0u8; 65536];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}
fn snapshot(lib: &Library, file: &mut FileRecord, path: &Path) -> Result<()> {
    if file.hash.is_empty() {
        file.hash = digest(path)?;
    }
    if file.source.is_some() && file.size > 100 * 1024 * 1024 {
        return Ok(());
    }
    let dest = object(lib, &file.hash)?;
    if !dest.is_file() {
        fs::create_dir_all(dest.parent().unwrap())?;
        let temp = dest.with_extension(uid());
        fs::copy(path, &temp)?;
        if digest(&temp)? != file.hash {
            fs::remove_file(temp)?;
            return Err("快照过程中源文件发生变化".into());
        }
        if let Err(e) = fs::rename(&temp, &dest) {
            let _ = fs::remove_file(temp);
            if !dest.is_file() {
                return Err(e.into());
            }
        }
    }
    file.saved = true;
    Ok(())
}
fn safe(name: &str) -> bool {
    !name.is_empty()
        && !name.contains(['\\', ':'])
        && name
            .split('/')
            .all(|s| !s.is_empty() && s != "." && s != ".." && index::allowed(Path::new(s)))
}
fn scan(root: &Path, home: &Path, lazy: bool) -> Result<Files> {
    if root.canonicalize()? != root {
        return Err("任务目录无效".into());
    }
    let mut files = Files::new();
    for e in WalkDir::new(root)
        .into_iter()
        .filter_entry(|e| e.depth() == 0 || (e.path() != home && index::allowed(e.path())))
    {
        let e = e?;
        if !e.file_type().is_file() || index::kind(e.path()) == "其他" {
            continue;
        }
        let path = e
            .path()
            .strip_prefix(root)?
            .to_string_lossy()
            .replace('\\', "/");
        if !safe(&path) || e.path().canonicalize()? != e.path() {
            continue;
        }
        let meta = e.metadata()?;
        files.insert(
            path.clone(),
            FileRecord {
                path,
                hash: if lazy {
                    String::new()
                } else {
                    digest(e.path())?
                },
                modified: meta.modified().ok(),
                size: meta.len(),
                role: "output".into(),
                source: None,
                original: None,
                saved: false,
                changed: false,
            },
        );
    }
    Ok(files)
}
fn versions(db: &Connection, id: Option<&str>) -> Result<Vec<Version>> {
    let mut stmt=db.prepare("SELECT v.id,artifact,run,version,title,kind,v.files,details,parent,r.project,r.workspace,r.started,a.archived,(SELECT root FROM project_workspaces WHERE workspace=r.workspace) FROM artifact_versions v JOIN artifacts a ON a.id=v.artifact JOIN research_runs r ON r.id=v.run WHERE ?1 IS NULL OR v.id=?1 ORDER BY v.rowid DESC")?;
    let rows = stmt.query_map([id], |r| {
        Ok(Version {
            id: r.get(0)?,
            artifact: r.get(1)?,
            run: r.get(2)?,
            version: r.get(3)?,
            title: r.get(4)?,
            kind: r.get(5)?,
            files: serde_json::from_str(&r.get::<_, String>(6)?).unwrap_or_default(),
            details: serde_json::from_str(&r.get::<_, String>(7)?).unwrap_or_default(),
            parent: r.get(8)?,
            project: r.get(9)?,
            workspace: r.get(10)?,
            started: r.get(11)?,
            archived: r.get(12)?,
            output_root: r.get(13)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}
fn version(db: &Connection, id: &str) -> Result<Version> {
    versions(db, Some(id))?
        .pop()
        .ok_or_else(|| "成果版本不存在".into())
}
fn original(lib: &Library, f: &FileRecord) -> Result<PathBuf> {
    let p = if f.saved {
        object(lib, &f.hash)?
    } else {
        resolve(&lib.db()?, f.source.as_deref().ok_or("无可用快照")?)?
    };
    if digest(&p)? != f.hash {
        return Err(format!("文件已变化，无法还原 {}", f.path).into());
    }
    Ok(p)
}
pub fn begin(
    lib: &Library,
    req: &mut RunTurnRequest,
    project: &str,
    prompt: &str,
    copies: Vec<(String, String)>,
    reuse: Option<String>,
    revise: bool,
) -> Result<Task> {
    let db = lib.db()?;
    let workspace = req.workspace_id.clone().ok_or("缺少会话")?;
    let direct = req.project_path.is_some();
    let root = if let Some(p) = &req.project_path {
        Path::new(p).canonicalize()?
    } else {
        lib.home.join("workspaces").join(&workspace)
    };
    if !direct {
        fs::create_dir_all(&root)?;
        db.execute(
            "INSERT OR IGNORE INTO sessions VALUES(?,?)",
            params![workspace, project],
        )?;
    }
    if direct && (root.starts_with(&lib.home) || root.parent().is_none()) {
        return Err("不能直接在应用数据目录中运行任务".into());
    }
    let mut sources: BTreeMap<_, _> = copies.into_iter().collect();
    let mut base = None;
    let mut reused = BTreeMap::new();
    if let Some(id) = reuse {
        if req.permission_mode == crate::agent::PermissionMode::Default
            || (req.control.is_none()
                && req.permission_mode == crate::agent::PermissionMode::DangerFullAccess)
        {
            req.permission_mode = crate::agent::PermissionMode::Workspace;
        }
        let v = version(&db, &id)?;
        if direct || v.project != project {
            return Err("请在成果所属项目的隔离会话引用该版本".into());
        }
        let dir = format!("reuse-{}", uid());
        fs::create_dir(root.join(&dir))?;
        for f in &v.files {
            if !safe(&f.path) {
                return Err("无效材料路径".into());
            }
            let name = format!("{dir}/{}", f.path);
            reused.insert(name.clone(), f.original.clone());
            let dest = root.join(&name);
            fs::create_dir_all(dest.parent().unwrap())?;
            fs::copy(original(lib, f)?, &dest)?;
            if let Some(src) = &f.source {
                sources.insert(name, src.clone());
            }
        }
        req.prompt = format!(
            "已引用成果《{}》v{}，材料位于 {}，请将新结果保存到工作目录顶层，勿改写引用材料。\n{}",
            v.title, v.version, dir, req.prompt
        );
        if revise {
            base = Some(v)
        }
    }
    let project_dir = direct && !project.is_empty();
    let mut before = scan(&root, &lib.home, project_dir)?;
    let mut inputs = Files::new();
    for (name, f) in &mut before {
        if sources.contains_key(name) || reused.contains_key(name) {
            f.source = sources.remove(name);
            f.original = reused.remove(name).flatten();
            f.role = "input".into();
            snapshot(lib, f, &root.join(name))?;
            inputs.insert(name.clone(), f.clone());
        }
    }
    let id = uid();
    let tx = db.unchecked_transaction()?;
    tx.execute(
        "INSERT INTO research_runs(id,workspace,project,prompt) VALUES(?,?,?,?)",
        params![id, workspace, project, prompt],
    )?;
    if project_dir {
        let baseline = before
            .iter()
            .map(|(name, f)| (name, stamp(f.size, f.modified)))
            .collect::<BTreeMap<_, _>>();
        tx.execute(
            "INSERT INTO run_baselines VALUES(?,?,?)",
            params![
                id,
                root.to_string_lossy(),
                serde_json::to_string(&baseline)?
            ],
        )?;
    }
    if !project.is_empty() {
        use crate::agent::{ApprovalPolicy, PermissionMode};
        let access = match (req.permission_mode, req.control.as_ref().map(|c| &c.policy)) {
            // These presets use Codex's tool approval before dispatch. Retain the
            // immutable run, revision and membership checks inside the MCP service.
            (PermissionMode::ReadOnly, Some(ApprovalPolicy::Manual))
            | (PermissionMode::Workspace, Some(ApprovalPolicy::AutoReview))
            | (PermissionMode::DangerFullAccess, Some(_)) => "write",
            (
                PermissionMode::Workspace,
                Some(ApprovalPolicy::Granular {
                    mcp_elicitations: false,
                    ..
                }),
            ) => "read",
            (PermissionMode::Workspace, Some(_)) => "ask",
            _ => "read",
        };
        tx.execute(
            "INSERT OR REPLACE INTO resource_write_access(workspace,run,mode) VALUES(?,?,?)",
            params![workspace, id, access],
        )?;
        if !direct && access != "read" {
            req.prompt.push_str("\n用户要求修改项目原件时，用 list_project_files 找到具体文件 ID，read_resource 获取原文和 revision，再用 edit_resource 修改原件。程序项目是目录，按成员文件编辑。仅生成合并结果时请在工作目录创建新成果，保留原件。");
        }
    }
    tx.commit()?;
    if !direct || !project.is_empty() {
        req.prompt.push_str("\n仅当本轮确实生成或修改科研输出文件时调用 register_artifact。查询、归并、收录、标签、撤销等纯管理操作不登记成果，完成即停止。inputs、scripts、outputs 是 JSON 参数名，不是目录名，值为文件实际相对路径。例如 {\"inputs\":[\"input.csv\"],\"scripts\":[\"plot.py\"],\"outputs\":[\"figure.svg\"]}。不得为登记而创建目录或移动文件。请附 title、description、parameters。");
    }
    Ok(Task {
        id,
        workspace,
        root,
        before,
        project_dir,
        inputs,
        base,
    })
}
fn group(path: &str) -> (String, String) {
    let p = Path::new(path);
    let ty = index::kind(p);
    if matches!(ty, "图片" | "图表" | "文献") {
        (
            p.with_extension("").to_string_lossy().into_owned(),
            "图像".into(),
        )
    } else {
        (path.into(), ty.into())
    }
}
fn names<'a>(v: &'a Value, key: &str) -> impl Iterator<Item = &'a str> {
    v[key]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
}
pub(super) fn record_read(
    db: &Connection,
    session: &str,
    id: &str,
    start: i64,
    text: &str,
) -> Result<()> {
    let run: Option<String> = db
        .query_row(
            "SELECT id FROM research_runs WHERE workspace=? AND status='running'",
            [session],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(run) = run {
        let hash = digest(&resolve(db, id)?)?;
        db.execute(
            "INSERT OR IGNORE INTO run_reads VALUES(?,?,?,?,?)",
            params![run, id, start, hash, text],
        )?;
    }
    Ok(())
}
fn stamp(size: u64, time: Option<std::time::SystemTime>) -> String {
    format!(
        "{}:{}",
        size,
        time.and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_nanos())
            .unwrap_or_default()
    )
}
pub(super) fn register(db: &Connection, session: &str, v: &Value) -> Result<Value> {
    if v.to_string().len() > 32000
        || names(v, "outputs").next().is_none()
        || !["outputs", "inputs", "scripts"]
            .iter()
            .all(|k| names(v, k).all(safe))
    {
        return Err("请提供有效的相对路径和输出文件".into());
    }
    if let Some((root,baseline))=db.query_row("SELECT b.root,b.files FROM run_baselines b JOIN research_runs r ON b.run=r.id WHERE r.workspace=? AND r.status='running'",[session],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?))).optional()?{
        let before:BTreeMap<String,String>=serde_json::from_str(&baseline)?;
        for name in names(v,"outputs").filter(|n|!names(v,"scripts").any(|s|s==*n)){
            let path=Path::new(&root).join(name);
            if !path.is_file()||path.canonicalize()?!=path||index::kind(&path)=="其他"{return Err("输出文件不存在或格式不支持，请检查工作目录相对路径".into())}
            let meta=path.metadata()?;
            if before.get(name)==Some(&stamp(meta.len(),meta.modified().ok())){return Err("输出文件本轮没有变化。资源管理操作无需登记成果".into())}
        }
    }
    if db.execute("UPDATE research_runs SET declarations=json_insert(declarations,'$[#]',json(?)) WHERE workspace=? AND status='running' AND json_array_length(declarations)<50",params![v.to_string(),session])?!=1{return Err("没有可登记的当前任务".into())}
    Ok(json!({"status":"待任务结束时校验"}))
}
pub fn finish(lib: &Library, task: &Task, status: &str, steps: &Value) -> Result<usize> {
    let mut db = lib.db()?;
    let mut after = scan(&task.root, &lib.home, task.project_dir)?;
    let mut outputs = Files::new();
    for (name, f) in &mut after {
        if task.before.get(name).is_some_and(|b| {
            if task.project_dir {
                b.size == f.size && b.modified.is_some() && b.modified == f.modified
            } else {
                b.hash == f.hash
            }
        }) {
            continue;
        }
        snapshot(lib, f, &task.root.join(name))?;
        outputs.insert(name.clone(), f.clone());
    }
    let declarations: Vec<Value> = serde_json::from_str(&db.query_row(
        "SELECT declarations FROM research_runs WHERE id=?",
        [&task.id],
        |r| r.get::<_, String>(0),
    )?)?;
    let mut inputs = task.inputs.clone();
    let mut reads = db.prepare("SELECT asset,start,original,excerpt FROM run_reads WHERE run=?")?;
    let rows = reads.query_map([&task.id], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, i64>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, String>(3)?,
        ))
    })?;
    for row in rows {
        let (src, start, hash, excerpt) = row?;
        let path = format!("excerpt/{src}-{start}.txt");
        let h = hex::encode(Sha256::digest(excerpt.as_bytes()));
        let dest = object(lib, &h)?;
        fs::create_dir_all(dest.parent().unwrap())?;
        if !dest.exists() {
            fs::write(&dest, &excerpt)?;
        }
        inputs.insert(
            path.clone(),
            FileRecord {
                path,
                hash: h,
                modified: None,
                size: excerpt.len() as u64,
                source: Some(src),
                original: Some(hash),
                saved: true,
                role: "excerpt".into(),
                changed: false,
            },
        );
    }
    drop(reads);
    let mut groups: Vec<(Vec<String>, Value)> = vec![];
    let mut used = HashSet::new();
    for mut d in declarations {
        let mut paths = names(&d, "outputs").map(String::from).collect::<Vec<_>>();
        if paths.iter().any(|n| !names(&d, "scripts").any(|s| s == n)) {
            paths.retain(|n| !names(&d, "scripts").any(|s| s == n));
            d["outputs"] = json!(paths);
        }
        if paths.is_empty()
            || !paths
                .iter()
                .all(|s| outputs.contains_key(s) && !used.contains(s))
            || !names(&d, "inputs")
                .chain(names(&d, "scripts"))
                .all(|n| after.contains_key(n))
        {
            continue;
        }
        used.extend(paths.iter().cloned());
        groups.push((paths, d));
    }
    // A revision's declared helper scripts are already snapshotted on the result.
    // Reserve them only after validating every declaration so an explicit code
    // output can still be registered separately, regardless of declaration order.
    if task.base.is_some() {
        for (_, declaration) in &groups {
            used.extend(names(declaration, "scripts").map(String::from));
        }
    }
    let mut fallback = BTreeMap::<String, Vec<String>>::new();
    for name in outputs.keys().filter(|n| !used.contains(*n)) {
        // Keep source edits in the run log without creating a new artifact for every module.
        if task.project_dir && index::kind(Path::new(name)) == "代码" {
            continue;
        }
        fallback
            .entry(group(name).0)
            .or_default()
            .push(name.clone());
    }
    groups.extend(fallback.into_values().map(|files| (files, Value::Null)));
    let tx = db.transaction()?;
    let mut run_files = inputs
        .values()
        .chain(outputs.values())
        .cloned()
        .collect::<Vec<_>>();
    for (path, prior) in &task.before {
        if !after.contains_key(path) {
            let mut f = prior.clone();
            f.role = "deleted".into();
            run_files.push(f);
        }
    }
    tx.execute(
        "UPDATE research_runs SET finished=unixepoch(),status=?,steps=?,files=? WHERE id=?",
        params![
            status,
            steps.to_string(),
            serde_json::to_string(&run_files)?,
            task.id
        ],
    )?;
    if status != "completed" {
        tx.commit()?;
        return Ok(0);
    }
    let created = groups.len();
    let mut revised = false;
    let matching = task
        .base
        .as_ref()
        .map(|v| {
            groups
                .iter()
                .filter(|(paths, _)| group(&paths[0]).1 == v.kind)
                .count()
        })
        .unwrap_or(0);
    for (paths, d) in groups {
        let (stem, kind) = group(&paths[0]);
        let mut files = paths.iter().map(|n| outputs[n].clone()).collect::<Vec<_>>();
        let mut related = inputs.clone();
        if d.is_null() {
            for (n, f) in &outputs {
                if !task.project_dir && matches!(index::kind(Path::new(n)), "代码" | "数据") {
                    let mut other = f.clone();
                    other.role = "related".into();
                    related.insert(n.clone(), other);
                }
            }
        } else {
            for key in ["inputs", "scripts"] {
                for name in names(&d, key) {
                    let mut f = task.inputs.get(name).unwrap_or(&after[name]).clone();
                    snapshot(lib, &mut f, &task.root.join(name))?;
                    f.role = key.into();
                    related.insert(name.into(), f);
                }
            }
        }
        files.extend(related.into_values().filter(|f| !paths.contains(&f.path)));
        let parent = task
            .base
            .as_ref()
            .filter(|v| !revised && matching == 1 && v.kind == kind);
        let artifact = if let Some(v) = parent {
            revised = true;
            tx.execute("UPDATE artifacts SET archived=0 WHERE id=?", [&v.artifact])?;
            v.artifact.clone()
        } else {
            tx.query_row("INSERT INTO artifacts(id,workspace,stem) VALUES(?,?,?) ON CONFLICT(workspace,stem) DO UPDATE SET archived=0 RETURNING id",params![uid(),task.workspace,stem],|r|r.get(0))?
        };
        if d.is_null() && parent.is_none() {
            let previous=tx.query_row("SELECT files FROM artifact_versions WHERE artifact=? ORDER BY version DESC LIMIT 1",[&artifact],|r|r.get::<_,String>(0)).optional()?;
            if let Some(previous) = previous {
                for mut old in serde_json::from_str::<Vec<FileRecord>>(&previous)? {
                    if old.role != "output"
                        && let Some(f) = after.get_mut(&old.path)
                        && f.hash.is_empty()
                    {
                        f.hash = digest(&task.root.join(&old.path))?;
                    }
                    if old.role != "output"
                        && after
                            .get(&old.path)
                            .is_some_and(|current| current.hash == old.hash)
                        && !files.iter().any(|f| f.path == old.path)
                    {
                        old.role = "prior".into();
                        files.push(old);
                    }
                }
            }
        }
        let title = d["title"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| Path::new(&stem).file_name().unwrap().to_str().unwrap());
        tx.execute("INSERT INTO artifact_versions(id,artifact,run,version,title,kind,files,details,parent) SELECT ?1,?2,?3,coalesce(max(version),0)+1,?4,?5,?6,?7,?8 FROM artifact_versions WHERE artifact=?2",params![uid(),artifact,task.id,title,kind,serde_json::to_string(&files)?,d.to_string(),parent.map(|p|&p.id)])?;
    }
    tx.commit()?;
    Ok(created)
}
#[tauri::command]
pub async fn artifact_history(
    library: State<'_, Arc<Library>>,
) -> std::result::Result<Value, String> {
    let lib = library.inner().clone();
    tauri::async_runtime::spawn_blocking(move || history_data(&lib))
        .await
        .map_err(fail)?
        .map_err(fail)
}
fn history_data(lib: &Library) -> Result<Value> {
    let db = lib.db()?;
    let mut all = versions(&db, None)?;
    let mut cache = BTreeMap::new();
    for v in &mut all {
        for f in &mut v.files {
            if let Some(src) = &f.source {
                let hash = cache
                    .entry(src.clone())
                    .or_insert_with(|| resolve(&db, src).and_then(|p| digest(&p)).ok());
                f.changed = hash.as_ref() != Some(f.original.as_ref().unwrap_or(&f.hash));
            }
        }
    }
    let mut stmt=db.prepare("SELECT id,workspace,project,prompt,started,status,steps,files,message,finished FROM research_runs ORDER BY rowid DESC")?;
    let runs=stmt.query_map([],|r|Ok(json!({"id":r.get::<_,String>(0)?,"workspace":r.get::<_,String>(1)?,"project":r.get::<_,String>(2)?,"prompt":r.get::<_,String>(3)?,"started":r.get::<_,i64>(4)?,"status":r.get::<_,String>(5)?,"steps":serde_json::from_str::<Value>(&r.get::<_,String>(6)?).unwrap_or_default(),"files":serde_json::from_str::<Value>(&r.get::<_,String>(7)?).unwrap_or_default(),"message":r.get::<_,String>(8)?,"finished":r.get::<_,Option<i64>>(9)?})))?.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(json!({"versions":all,"runs":runs}))
}
#[tauri::command]
pub fn archive_artifact(
    library: State<'_, Arc<Library>>,
    id: String,
    archive: bool,
) -> std::result::Result<(), String> {
    library
        .db()
        .map_err(fail)?
        .execute(
            "UPDATE artifacts SET archived=? WHERE id=?",
            params![archive, id],
        )
        .map_err(fail)?;
    Ok(())
}
#[tauri::command]
pub fn artifact_preview(
    library: State<'_, Arc<Library>>,
    id: String,
    path: String,
) -> std::result::Result<tauri::ipc::Response, String> {
    let v = version(&library.db().map_err(fail)?, &id).map_err(fail)?;
    let f = v
        .files
        .iter()
        .find(|f| f.path == path && f.saved && f.size <= 32 * 1024 * 1024)
        .ok_or("无可用预览")?;
    Ok(tauri::ipc::Response::new(
        fs::read(original(&library, f).map_err(fail)?).map_err(fail)?,
    ))
}
fn export(lib: &Library, id: &str, path: &Path) -> Result<()> {
    if !path
        .extension()
        .is_some_and(|x| x.eq_ignore_ascii_case("zip"))
    {
        return Err("请选择 .zip 路径".into());
    }
    let db = lib.db()?;
    let v = version(&db, id)?;
    let inputs = v
        .files
        .iter()
        .map(|f| original(lib, f))
        .collect::<Result<Vec<_>>>()?;
    let out = fs::File::create_new(path)?;
    let write = || -> Result<()> {
        let mut zip = ZipWriter::new(out);
        let opts = SimpleFileOptions::default();
        for (f, src) in v.files.iter().zip(inputs) {
            if !safe(&f.path) {
                return Err("路径无效".into());
            }
            zip.start_file(format!("materials/{}", f.path), opts)?;
            std::io::copy(&mut fs::File::open(src)?, &mut zip)?;
        }
        zip.start_file("manifest.json", opts)?;
        zip.write_all(&serde_json::to_vec_pretty(&v)?)?;
        zip.start_file("README.txt", opts)?;
        zip.write_all("SciBento 科研材料包。manifest.json 包含文件角色与 SHA-256。related 表示同轮文件，不代表已验证依赖。未包含运行环境，请在执行前检查代码。".as_bytes())?;
        zip.finish()?;
        Ok(())
    };
    if let Err(e) = write() {
        let _ = fs::remove_file(path);
        return Err(e);
    }
    Ok(())
}
#[tauri::command]
pub async fn export_artifact(
    library: State<'_, Arc<Library>>,
    id: String,
    path: String,
) -> std::result::Result<(), String> {
    let lib = library.inner().clone();
    tauri::async_runtime::spawn_blocking(move || export(&lib, &id, Path::new(&path)))
        .await
        .map_err(fail)?
        .map_err(fail)
}
#[tauri::command]
pub fn chat_history(
    library: State<'_, Arc<Library>>,
    save: Option<Value>,
) -> std::result::Result<Vec<Value>, String> {
    let db = library.db().map_err(fail)?;
    if let Some(v) = save {
        let id = v["id"].as_str().ok_or("无效会话")?;
        db.execute(
            "INSERT OR REPLACE INTO chat_history VALUES(?,?)",
            params![id, v.to_string()],
        )
        .map_err(fail)?;
        return Ok(vec![]);
    }
    let mut stmt = db
        .prepare("SELECT data FROM chat_history ORDER BY rowid DESC")
        .map_err(fail)?;
    let rows = stmt
        .query_map([], |r| r.get::<_, String>(0))
        .map_err(fail)?;
    Ok(rows
        .flatten()
        .filter_map(|row| serde_json::from_str(&row).ok())
        .collect())
}
pub fn failed(lib: &Library, id: &str, message: &str) {
    if let Ok(db) = lib.db() {
        let _ = db.execute(
            "UPDATE research_runs SET finished=unixepoch(),status='failed',message=? WHERE id=?",
            params![message, id],
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn request(session: &str) -> RunTurnRequest {
        serde_json::from_value(json!({"workspaceId":session,"prompt":"plot"})).unwrap()
    }
    #[test]
    fn revision_keeps_declared_script_without_a_duplicate_artifact() -> Result<()> {
        let home = std::env::temp_dir().canonicalize()?.join(uid());
        fs::create_dir(&home)?;
        let lib = Library::open(&home)?;
        let db = lib.db()?;
        let mut first = request("session-first");
        let task = begin(&lib, &mut first, "", "plot", vec![], None, false)?;
        fs::write(task.root.join("plot.svg"), "original")?;
        finish(&lib, &task, "completed", &json!([]))?;
        let parent = versions(&db, None)?.remove(0);
        let mut next = request("session-revise");
        let task = begin(
            &lib,
            &mut next,
            "",
            "revise",
            vec![],
            Some(parent.id.clone()),
            true,
        )?;
        fs::write(task.root.join("blue.svg"), "revised")?;
        fs::write(task.root.join("blue.py"), "print(15)")?;
        register(
            &db,
            "session-revise",
            &json!({"outputs":["blue.svg"],"scripts":["blue.py"]}),
        )?;
        assert_eq!(finish(&lib, &task, "completed", &json!([]))?, 1);
        let updated = versions(&db, None)?.remove(0);
        assert_eq!(updated.version, 2);
        assert_eq!(updated.parent.as_ref(), Some(&parent.id));
        assert!(
            updated
                .files
                .iter()
                .any(|f| f.path == "blue.py" && f.role == "scripts" && f.saved)
        );
        drop(db);
        drop(lib);
        fs::remove_dir_all(home)?;
        Ok(())
    }

    #[test]
    fn versions_preserve_inputs_group_formats_and_export_original_bytes() -> Result<()> {
        let home = std::env::temp_dir().canonicalize()?.join(uid());
        fs::create_dir(&home)?;
        let lib = Library::open(&home)?;
        let src = home.join("library/managed/raw.csv");
        fs::write(&src, "x,y\n1,2")?;
        lib.scan()?;
        let db = lib.db()?;
        let id = catalog(&db, "raw.csv", None)?.assets[0].id.clone();
        let mut req = request("session-abc");
        let ids = vec![id.clone()];
        let copies = prepare_turn(&lib, &mut req, "", true, &ids, &ids)?;
        let input = copies[0].0.clone();
        let t = begin(&lib, &mut req, "", "plot", copies, None, false)?;
        fs::write(t.root.join("fig.svg"), "original")?;
        fs::write(t.root.join("fig.png"), "image")?;
        fs::write(t.root.join("plot.py"), "print(42)")?;
        fs::write(t.root.join("processed.csv"), "x,y\n1,2")?;
        assert!(register(&db, "session-abc", &json!({"outputs":["../outside.png"]})).is_err());
        register(
            &db,
            "session-abc",
            &json!({"title":"结果","outputs":["fig.svg","fig.png"],"scripts":["plot.py"],"inputs":[input]}),
        )?;
        assert_eq!(finish(&lib, &t, "completed", &json!([]))?, 3);
        let list = versions(&db, None)?;
        let v = list.iter().find(|v| v.title == "结果").unwrap();
        assert_eq!(v.files.len(), 4);
        assert_eq!(
            v.files
                .iter()
                .find(|f| f.path == input)
                .unwrap()
                .source
                .as_ref(),
            Some(&id)
        );
        let next = begin(&lib, &mut req, "", "update", vec![], None, false)?;
        fs::write(t.root.join("fig.svg"), "new")?;
        fs::write(&src, "x,y\n2,3")?;
        finish(&lib, &next, "completed", &json!([]))?;
        assert!(
            versions(&db, None)?
                .iter()
                .any(|x| x.artifact == v.artifact && x.version == 2)
        );
        let data = history_data(&lib)?;
        assert!(
            data["versions"][0]["files"]
                .as_array()
                .unwrap()
                .iter()
                .any(|f| f["changed"] == true && f["role"] == "prior")
        );
        let archive = home.join("study.zip");
        export(&lib, &v.id, &archive)?;
        assert!(export(&lib, &v.id, &archive).is_err());
        let mut zip = zip::ZipArchive::new(fs::File::open(&archive)?)?;
        let mut buf = String::new();
        zip.by_name("materials/fig.svg")?.read_to_string(&mut buf)?;
        assert_eq!(buf, "original");
        let mut other = request("session-revision");
        let rev = begin(
            &lib,
            &mut other,
            "",
            "revise",
            vec![],
            Some(v.id.clone()),
            true,
        )?;
        fs::write(rev.root.join("revised.svg"), "v3")?;
        finish(&lib, &rev, "completed", &json!([]))?;
        assert!(versions(&db, None)?.iter().any(|x| x.artifact == v.artifact
            && x.version == 3
            && x.parent.as_ref() == Some(&v.id)));
        let fail = begin(&lib, &mut other, "", "failed", vec![], None, false)?;
        fs::write(fail.root.join("invalid.png"), "invalid")?;
        assert_eq!(finish(&lib, &fail, "failed", &json!([]))?, 0);
        assert!(!versions(&db, None)?.iter().any(|x| x.run == fail.id));
        drop(zip);
        drop(db);
        fs::remove_dir_all(home)?;
        Ok(())
    }
}
