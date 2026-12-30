pub mod artifacts;
mod index;
mod management;
mod organize;
pub use organize::*;
mod resource_edit;
mod tools;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
    process::Command,
    sync::{Arc, Mutex},
};
use tauri::{AppHandle, Emitter, State};
#[cfg(test)]
use tools::prepare_turn;
pub use tools::{prepare_scoped, serve};
use uuid::Uuid;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
pub struct Library {
    home: PathBuf,
    scanning: Mutex<()>,
}
#[derive(Serialize, Deserialize, Clone)]
pub struct Project {
    id: String,
    name: String,
    root: String,
    description: String,
    archived: bool,
}
#[derive(Serialize, Debug)]
pub struct Asset {
    id: String,
    name: String,
    path: String,
    kind: String,
    size: i64,
    modified: i64,
    tags: String,
    favorite: bool,
    origin: String,
    external: String,
    projects: Vec<String>,
    indexed: bool,
    summary: String,
    suggested_tags: String,
    parents: std::collections::BTreeMap<String, String>,
}
#[derive(Serialize)]
pub struct Catalog {
    projects: Vec<Project>,
    assets: Vec<Asset>,
}
fn uid() -> String {
    Uuid::new_v4().simple().to_string()
}
fn fail(e: impl std::fmt::Display) -> String {
    e.to_string()
}
impl Library {
    pub(crate) fn tex_inventory(
        &self,
    ) -> std::result::Result<Vec<(String, PathBuf, PathBuf)>, String> {
        let db = self.db().map_err(fail)?;
        let mut stmt=db.prepare("SELECT i.project,p.root,i.path FROM inventory i JOIN projects p ON p.id=i.project WHERE p.archived=0 AND lower(substr(i.rel,-4))='.tex' AND i.id<>''").map_err(fail)?;
        stmt.query_map([], |r| {
            Ok((
                r.get(0)?,
                PathBuf::from(r.get::<_, String>(1)?),
                PathBuf::from(r.get::<_, String>(2)?),
            ))
        })
        .map_err(fail)?
        .collect::<rusqlite::Result<_>>()
        .map_err(fail)
    }

    fn db(&self) -> Result<Connection> {
        let db = Connection::open(self.home.join("research.sqlite3"))?;
        db.busy_timeout(std::time::Duration::from_secs(8))?;
        Ok(db)
    }
    pub fn open(home: &Path) -> Result<Self> {
        let library = Self {
            home: home.canonicalize()?,
            scanning: Mutex::new(()),
        };
        fs::create_dir_all(library.home.join("library/managed"))?;
        library.db()?.execute_batch(include_str!("schema.sql"))?;
        library.db()?.execute("UPDATE research_runs SET status='interrupted',finished=unixepoch() WHERE status='running'",[])?;
        Ok(library)
    }
    fn save(&self, mut p: Project, create: bool) -> Result<String> {
        let db = self.db()?;
        p.name = p.name.trim().to_string();
        if p.name.is_empty() {
            return Err("请填写项目名称".into());
        }
        if !p.id.is_empty() {
            if db.execute(
                "UPDATE projects SET name=?1,description=?2,archived=?3 WHERE id=?4",
                params![p.name, p.description, p.archived, p.id],
            )? == 0
            {
                return Err("项目不存在".into());
            }
            return Ok(p.id);
        }
        let mut root = Path::new(&p.root).canonicalize()?;
        if !root.is_dir() || root.starts_with(&self.home) || root.parent().is_none() {
            return Err("请选择有效的科研文件夹".into());
        }
        if create {
            if p.name.contains(['/', '\\', ':']) || p.name.starts_with('.') {
                return Err("请使用有效的文件夹名称".into());
            }
            root.push(&p.name);
            fs::create_dir(&root).map_err(|e| match e.kind() {
                std::io::ErrorKind::AlreadyExists => {
                    "同名文件夹已存在，请更换名称或选择「绑定已有文件夹」".to_string()
                }
                _ => format!("无法创建项目文件夹：{e}"),
            })?;
        }
        let root = root.to_str().ok_or("路径无法解码")?;
        if db
            .prepare("SELECT 1 FROM projects WHERE root=?")?
            .exists([root])?
        {
            return Err("此文件夹已绑定，请检查已有或已归档项目".into());
        }
        let id = uid();
        db.execute(
            "INSERT INTO projects VALUES(?,?,?,?,0)",
            params![id, p.name, root, p.description],
        )?;
        Ok(id)
    }
}
fn projects(db: &Connection) -> Result<Vec<Project>> {
    let mut stmt = db
        .prepare("SELECT id,name,root,description,archived FROM projects ORDER BY archived,name")?;
    Ok(stmt
        .query_map([], |r| {
            Ok(Project {
                id: r.get(0)?,
                name: r.get(1)?,
                root: r.get(2)?,
                description: r.get(3)?,
                archived: r.get(4)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?)
}
fn catalog(db: &Connection, query: &str, scope: Option<&str>) -> Result<Catalog> {
    let term = query.trim();
    let pattern = format!(
        "%{}%",
        term.replace('!', "!!")
            .replace('%', "!%")
            .replace('_', "!_")
    );
    let mut stmt=db.prepare("WITH info AS (SELECT path AS location,summary AS info,size AS bytes FROM inventory WHERE visible=1 AND summary<>'' AND (?1 IS NULL OR project=?1) GROUP BY path)
    SELECT a.id,coalesce(nullif(json_extract(info,'$.title'),''),a.name),a.path,a.kind,coalesce(bytes,a.size),a.modified,a.tags,a.favorite,a.origin,a.external,
        (SELECT group_concat(project) FROM memberships WHERE asset=a.id),
        a.indexed,coalesce(json_extract(info,'$.note'),''),coalesce(json_extract(info,'$.tags'),''),
        (SELECT json_group_object(g.project,g.parent) FROM program_members g
         JOIN assets parent ON parent.id=g.parent AND parent.present=1
         JOIN memberships m ON m.asset=g.parent AND m.project=g.project WHERE g.child=a.id)
        FROM assets a LEFT JOIN info ON location=a.path WHERE present=1 AND
        (?1 IS NULL OR EXISTS(SELECT 1 FROM memberships m JOIN projects p ON p.id=m.project WHERE asset=a.id AND project=?1 AND p.archived=0))
        AND (?2='' OR info LIKE ?3 ESCAPE '!' OR a.name LIKE ?3 ESCAPE '!' OR a.tags LIKE ?3 ESCAPE '!' OR a.kind LIKE ?3 ESCAPE '!' OR a.path LIKE ?3 ESCAPE '!'
        OR a.rowid IN (SELECT rowid FROM asset_fts WHERE body LIKE ?3 ESCAPE '!'))
        ORDER BY modified DESC,name LIMIT CASE WHEN ?1 IS NULL THEN -1 ELSE 40 END")?;
    let assets = stmt
        .query_map(params![scope, term, pattern], |r| {
            Ok(Asset {
                id: r.get(0)?,
                name: r.get(1)?,
                path: r.get(2)?,
                kind: r.get(3)?,
                size: r.get(4)?,
                modified: r.get::<_, i64>(5)? / 1_000_000,
                tags: r.get(6)?,
                favorite: r.get(7)?,
                origin: r.get(8)?,
                external: r.get(9)?,
                projects: r
                    .get::<_, Option<String>>(10)?
                    .unwrap_or_default()
                    .split(',')
                    .filter(|v| !v.is_empty())
                    .map(String::from)
                    .collect(),
                indexed: r.get(11)?,
                summary: r.get(12)?,
                suggested_tags: r.get(13)?,
                parents: serde_json::from_str(&r.get::<_, String>(14)?).unwrap_or_default(),
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(Catalog {
        projects: projects(db)?,
        assets,
    })
}
fn resolve(db: &Connection, id: &str) -> Result<PathBuf> {
    let path: PathBuf = db
        .query_row(
            "SELECT path FROM assets WHERE id=?1 AND present=1 UNION ALL SELECT path FROM inventory i JOIN projects p ON p.id=i.project WHERE i.id=?1 AND p.archived=0",
            [id],
            |r| r.get::<_, String>(0),
        )
        .optional()?
        .ok_or("资源已失效，请重新扫描")?
        .into();
    if !(path.is_file()
        || (path.is_dir()
            && db
                .prepare("SELECT 1 FROM assets WHERE id=? AND origin='bundle' AND present=1")?
                .exists([id])?))
        || path.canonicalize()? != path
        || !index::allowed(&path)
    {
        return Err("文件已移动或不可访问".into());
    }
    Ok(path)
}
#[tauri::command]
pub async fn research_catalog(
    library: State<'_, Arc<Library>>,
    query: String,
    refresh: bool,
) -> std::result::Result<Catalog, String> {
    let library = library.inner().clone();
    tauri::async_runtime::spawn_blocking(move || -> Result<_> {
        if refresh {
            library.scan()?;
        }
        catalog(&library.db()?, &query, None)
    })
    .await
    .map_err(fail)?
    .map_err(fail)
}
#[tauri::command]
pub fn save_research_project(
    library: State<'_, Arc<Library>>,
    app: AppHandle,
    mut project: Project,
    create: bool,
) -> std::result::Result<String, String> {
    use tauri::Manager;
    if create && project.id.is_empty() && project.root.is_empty() {
        let parent = app
            .path()
            .home_dir()
            .map_err(fail)?
            .join("SciBento Projects");
        fs::create_dir_all(&parent).map_err(fail)?;
        project.root = parent.to_string_lossy().into_owned();
    }
    library.save(project, create).map_err(fail)
}
#[tauri::command]
pub fn update_resource(
    library: State<'_, Arc<Library>>,
    id: String,
    tags: String,
    favorite: bool,
    links: Vec<String>,
) -> std::result::Result<(), String> {
    let mut db = library.db().map_err(fail)?;
    let tx = db.transaction().map_err(fail)?;
    tx.execute(
        "UPDATE assets SET tags=?,favorite=? WHERE id=?",
        params![tags, favorite, id],
    )
    .map_err(fail)?;
    tx.execute("DELETE FROM memberships WHERE asset=? AND manual=1", [&id])
        .map_err(fail)?;
    for link in links {
        tx.execute(
            "INSERT OR IGNORE INTO memberships SELECT id,?,1 FROM projects WHERE id=?",
            params![id, link],
        )
        .map_err(fail)?;
    }
    tx.commit().map_err(fail)
}
#[tauri::command]
pub fn resource_bytes(
    library: State<'_, Arc<Library>>,
    id: String,
) -> std::result::Result<tauri::ipc::Response, String> {
    let path = resolve(&library.db().map_err(fail)?, &id).map_err(fail)?;
    if path.metadata().map_err(fail)?.len() > 32 * 1024 * 1024 {
        return Err("文件超过 32 MB，请使用原生软件打开".into());
    }
    Ok(tauri::ipc::Response::new(fs::read(path).map_err(fail)?))
}
#[tauri::command]
pub fn index_pdf_text(
    library: State<'_, Arc<Library>>,
    id: String,
    modified: i64,
    text: String,
) -> std::result::Result<(), String> {
    let db = library.db().map_err(fail)?;
    let tx = db.unchecked_transaction().map_err(fail)?;
    let row:i64=tx.query_row("SELECT rowid FROM assets WHERE id=? AND modified/1000000=? AND kind='文献' AND present=1",params![id,modified],|r|r.get(0)).map_err(fail)?;
    index::body(&tx, row, &text.chars().take(500000).collect::<String>()).map_err(fail)?;
    tx.commit().map_err(fail)
}
fn launch(path: &Path) -> Result<()> {
    #[cfg(target_os = "macos")]
    let program = "open";
    #[cfg(target_os = "windows")]
    let program = "explorer.exe";
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let program = "xdg-open";
    Command::new(program).arg(path).spawn()?;
    Ok(())
}
#[tauri::command]
pub fn open_resource(
    library: State<'_, Arc<Library>>,
    id: String,
    folder: bool,
    editor: Option<bool>,
) -> std::result::Result<(), String> {
    let path = resolve(&library.db().map_err(fail)?, &id).map_err(fail)?;
    if editor == Some(true) {
        #[cfg(target_os = "macos")]
        let mut cmd = Command::new("open");
        #[cfg(target_os = "macos")]
        cmd.args(["-a", "Visual Studio Code"]);
        #[cfg(not(target_os = "macos"))]
        let mut cmd = Command::new("code");
        cmd.arg(&path).spawn().map_err(fail)?;
        return Ok(());
    }
    if path.is_dir() {
        return launch(&path).map_err(fail);
    }
    if !folder && !index::can_open(&path) {
        return Err("此格式请在文件夹中手动打开".into());
    }
    launch(if folder {
        path.parent().unwrap()
    } else {
        &path
    })
    .map_err(fail)
}
pub use tools::config;
#[tauri::command]
pub fn show_research_output(
    library: State<'_, Arc<Library>>,
    workspace: String,
) -> std::result::Result<(), String> {
    let db = library.db().map_err(fail)?;
    if !db
        .prepare("SELECT 1 FROM sessions WHERE workspace=?")
        .map_err(fail)?
        .exists([&workspace])
        .map_err(fail)?
    {
        return Err("会话暂无工作目录".into());
    }
    let root = db
        .query_row(
            "SELECT root FROM project_workspaces WHERE workspace=?",
            [&workspace],
            |r| r.get::<_, String>(0),
        )
        .optional()
        .map_err(fail)?
        .map(PathBuf::from)
        .unwrap_or_else(|| library.home.join("workspaces").join(workspace));
    if root.canonicalize().map_err(fail)? != root {
        return Err("工作目录无效".into());
    }
    launch(&root).map_err(fail)
}

// Import creates a distinct file. Refuse both path redirection and overwrites.
fn import_root(home: &Path, db: &Connection, project: &str) -> Result<PathBuf> {
    let root = if project.is_empty() {
        home.join("library").join("managed")
    } else {
        projects(db)?
            .into_iter()
            .find(|p| p.id == project && !p.archived)
            .ok_or("目标项目不可用")?
            .root
            .into()
    };
    if !root.is_dir() || root.canonicalize()? != root {
        return Err("目标文件夹不可用".into());
    }
    Ok(root)
}
fn copy_resource(home: &Path, db: &Connection, source: &Path, project: &str) -> Result<PathBuf> {
    let root = import_root(home, db, project)?;
    let source = source.canonicalize()?;
    if !source.is_file() || !index::allowed(&source) {
        return Err("此文件不能导入".into());
    }
    let file = source.file_name().ok_or("缺少文件名")?;
    let dest = write_copy(root.join(file), fs::File::open(&source)?)?;
    db.execute(
        "INSERT OR IGNORE INTO imports VALUES(?)",
        [dest.to_string_lossy()],
    )?;
    Ok(dest)
}
fn write_copy(target: PathBuf, mut input: impl std::io::Read) -> Result<PathBuf> {
    let mut output = fs::File::create_new(&target)
        .map_err(|e| format!("无法创建副本，已有文件不会被覆盖。{e}"))?;
    if let Err(error) = std::io::copy(&mut input, &mut output).and_then(|_| output.sync_all()) {
        drop(output);
        let _ = fs::remove_file(&target);
        return Err(error.into());
    }
    Ok(target)
}
#[tauri::command]
pub async fn import_resource(
    library: State<'_, Arc<Library>>,
    source: String,
    project: String,
) -> std::result::Result<(), String> {
    let lib = library.inner().clone();
    tauri::async_runtime::spawn_blocking(move || -> Result<()> {
        copy_resource(&lib.home, &lib.db()?, Path::new(&source), &project)?;
        Ok(())
    })
    .await
    .map_err(fail)?
    .map_err(fail)
}

// WebView drops expose bytes without a native path. The two NUL-delimited
// UTF-8 fields precede the binary payload to avoid JSON-encoding large PDFs.
fn dropped_file(payload: &[u8]) -> Result<(&str, &str, &[u8])> {
    let mut parts = payload.splitn(3, |b| *b == 0);
    let project = std::str::from_utf8(parts.next().ok_or("无效项目")?)?;
    let name = std::str::from_utf8(parts.next().ok_or("缺少文件名")?)?;
    let path = Path::new(name);
    if name.contains(['/', '\\', ':'])
        || path.file_name().and_then(|n| n.to_str()) != Some(name)
        || !index::allowed(path)
    {
        return Err("不支持的文件名".into());
    }
    Ok((project, name, parts.next().ok_or("缺少文件内容")?))
}
#[tauri::command]
pub fn import_drop(
    library: State<'_, Arc<Library>>,
    request: tauri::ipc::Request<'_>,
) -> std::result::Result<(), String> {
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else {
        return Err("缺少文件".into());
    };
    let (project, name, content) = dropped_file(bytes).map_err(fail)?;
    let db = library.db().map_err(fail)?;
    let root = import_root(&library.home, &db, project).map_err(fail)?;
    let dest = write_copy(root.join(name), content).map_err(fail)?;
    db.execute(
        "INSERT OR IGNORE INTO imports VALUES(?)",
        [dest.to_string_lossy()],
    )
    .map_err(fail)?;
    Ok(())
}
#[test]
fn drops_require_a_single_allowed_filename_and_keep_binary_content() {
    for name in [
        "../bad",
        "/tmp/file",
        "..\\bad",
        "a:b",
        "secret.key",
        "",
        ".env",
    ] {
        assert!(dropped_file(format!("p\0{name}\0x").as_bytes()).is_err());
    }
    let packet = "p\0图.csv\0a\0b";
    assert_eq!(
        dropped_file(packet.as_bytes()).unwrap(),
        ("p", "图.csv", &b"a\0b"[..])
    );
}
