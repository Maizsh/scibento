use super::*;
use notify::{RecursiveMode, Watcher};
use std::{
    collections::HashSet,
    sync::mpsc,
    time::{Duration, UNIX_EPOCH},
};

pub(super) fn ext(path: &Path) -> String {
    path.extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_lowercase()
}
pub(super) fn allowed(path: &Path) -> bool {
    let n = path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_lowercase();
    !n.starts_with(['.', '~'])
        && !matches!(
            n.as_str(),
            "node_modules"
                | "target"
                | "dist"
                | "build"
                | "__pycache__"
                | "venv"
                | "credentials"
                | "credentials.json"
                | "secrets.json"
                | "id_rsa"
                | "id_ed25519"
                | "auth.json"
                | "passwords.txt"
        )
        && !matches!(
            ext(path).as_str(),
            "pem" | "key" | "p12" | "pfx" | "env" | "kdbx" | "sqlite" | "sqlite3" | "db"
        )
}
pub(super) fn kind(path: &Path) -> &'static str {
    match ext(path).as_str() {
        "pdf" => "文献",
        "svg" | "eps" => "图表",
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "tiff" | "tif" => "图片",
        "parquet" | "hdf5" | "npy" | "npz" | "csv" | "tsv" | "xlsx" | "xls" | "json" | "mat"
        | "opju" | "h5" => "数据",
        "vue" | "tsx" | "jsx" | "py" | "r" | "m" | "ipynb" | "jl" | "rs" | "js" | "ts" | "cpp" => {
            "代码"
        }
        "md" | "tex" | "bib" | "txt" | "docx" | "doc" | "rtf" => "文稿",
        "pptx" | "ppt" => "演示",
        _ => "其他",
    }
}
pub(super) fn can_open(p: &Path) -> bool {
    matches!(
        ext(p).as_str(),
        "pdf"
            | "png"
            | "jpg"
            | "jpeg"
            | "gif"
            | "webp"
            | "tif"
            | "tiff"
            | "xlsx"
            | "docx"
            | "pptx"
            | "csv"
            | "tsv"
            | "txt"
            | "md"
            | "tex"
            | "bib"
            | "opju"
    )
}
pub(super) fn text(p: &Path) -> bool {
    matches!(
        ext(p).as_str(),
        "csv"
            | "tsv"
            | "vue"
            | "tsx"
            | "jsx"
            | "json"
            | "py"
            | "r"
            | "m"
            | "ipynb"
            | "jl"
            | "rs"
            | "js"
            | "ts"
            | "cpp"
            | "md"
            | "tex"
            | "bib"
            | "txt"
            | "svg"
    )
}
pub(super) fn body(db: &Connection, row: i64, value: &str) -> Result<()> {
    db.execute("DELETE FROM asset_fts WHERE rowid=?", [row])?;
    if !value.is_empty() {
        db.execute(
            "INSERT INTO asset_fts(rowid,body) VALUES(?,?)",
            params![row, value],
        )?;
    }
    db.execute("UPDATE assets SET indexed=1 WHERE rowid=?", [row])?;
    Ok(())
}
#[derive(Default)]
struct Entry {
    path: PathBuf,
    name: String,
    origin: String,
    external: String,
    projects: Vec<String>,
}
type Entries = std::collections::BTreeMap<PathBuf, Entry>;
fn add(entries: &mut Entries, p: PathBuf, name: String, origin: &str, external: String) {
    if !p.is_file() || !allowed(&p) || p.canonicalize().ok().as_ref() != Some(&p) {
        return;
    }
    let e = entries.entry(p.clone()).or_default();
    e.path = p;
    e.name = name;
    e.origin = origin.into();
    e.external = external;
}
fn legacy(home: &Path, files: &mut Entries) -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Ok(db) = Connection::open_with_flags(
        home.join("scibento.db"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    ) && let Ok(mut stmt) = db.prepare("SELECT id,title FROM papers")
        && let Ok(rows) =
            stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
    {
        for (id, title) in rows.flatten() {
            if !id.bytes().all(|v| v.is_ascii_hexdigit()) {
                continue;
            }
            let p = home.join("papers").join(&id).join("source.pdf");
            add(
                files,
                p,
                format!("{}.pdf", title.trim_end_matches(".pdf")),
                "paper",
                id,
            );
        }
    }
    for (folder, meta, origin) in [
        ("latex_projects", "project.json", "latex"),
        ("presentation_projects", "presentation.json", "slides"),
    ] {
        for dir in fs::read_dir(home.join(folder))
            .into_iter()
            .flatten()
            .flatten()
        {
            let path = dir.path();
            if !dir.file_type().is_ok_and(|t| t.is_dir()) {
                continue;
            }
            let Some(v) = fs::read(path.join(meta))
                .ok()
                .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
            else {
                continue;
            };
            let root = v["rootPath"].as_str().map(PathBuf::from).unwrap_or(path);
            let Ok(root) = root.canonicalize() else {
                continue;
            };
            let file = if origin == "latex" {
                v["mainFile"].as_str().unwrap_or("main.tex")
            } else if root.join("source.pptx").exists() {
                "source.pptx"
            } else {
                "slides.md"
            };
            let p = root.join(file);
            if !p.starts_with(&root) || !p.is_file() {
                continue;
            }
            roots.push(root);
            add(
                files,
                p.clone(),
                format!("{}.{}", v["name"].as_str().unwrap_or(file), ext(&p)),
                origin,
                dir.file_name().to_string_lossy().into_owned(),
            );
        }
    }
    roots
}
impl Library {
    pub(super) fn scan(&self) -> Result<Vec<PathBuf>> {
        let _guard = self.scanning.lock().map_err(|_| "资源索引锁不可用")?;
        let mut db = self.db()?;
        let mut entries = Entries::new();
        let mut roots = legacy(&self.home, &mut entries);
        let managed = self.home.join("library/managed");
        if managed.canonicalize().ok().as_ref() == Some(&managed) {
            roots.push(managed.clone());
            for item in fs::read_dir(managed)?.flatten() {
                add(
                    &mut entries,
                    item.path(),
                    item.file_name().to_string_lossy().into_owned(),
                    "managed",
                    String::new(),
                );
            }
        }
        let mut inventory = Vec::new();
        for p in projects(&db)?.into_iter().filter(|p| !p.archived) {
            let root = PathBuf::from(&p.root);
            if root.canonicalize().ok().as_ref() != Some(&root) {
                continue;
            }
            roots.push(root);
            for file in organize::collect(&db, &p, &self.home)? {
                if file.visible {
                    let path = PathBuf::from(&file.path);
                    let e = entries.entry(path.clone()).or_insert_with(|| Entry {
                        name: path
                            .file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .into_owned(),
                        path,
                        origin: if file.group() { "bundle" } else { "folder" }.into(),
                        ..Default::default()
                    });
                    e.projects.push(p.id.clone());
                }
                inventory.push(file);
            }
        }
        for folder in ["papers", "presentation_projects", "latex_projects"] {
            roots.push(self.home.join(folder));
        }
        let tx = db.transaction()?;
        organize::store(&tx, &inventory)?;
        tx.execute("UPDATE assets SET present=0 WHERE present=1", [])?;
        tx.execute("DELETE FROM memberships WHERE manual=0", [])?;
        for e in entries.into_values() {
            let Ok(meta) = e.path.metadata() else {
                continue;
            };
            let Some(path) = e.path.to_str() else {
                continue;
            };
            let stamp = meta
                .modified()?
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos() as i64;
            let ty = if e.origin == "bundle" {
                "程序项目"
            } else if e.origin == "slides" {
                "演示"
            } else {
                kind(&e.path)
            };
            let (id,row,needs):(String,i64,bool)=tx.query_row("INSERT INTO assets(id,path,name,kind,size,modified,origin,external) VALUES(?,?,?,?,?,?,?,?)
                ON CONFLICT(path) DO UPDATE SET present=1,name=excluded.name,kind=excluded.kind,origin=excluded.origin,external=excluded.external,
                indexed=CASE WHEN modified=excluded.modified AND size=excluded.size THEN indexed ELSE 0 END,modified=excluded.modified,size=excluded.size
                RETURNING id,rowid,indexed=0",params![uid(),path,e.name,ty,meta.len() as i64,stamp,e.origin,e.external],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?)))?;
            for project in e.projects {
                tx.execute(
                    "INSERT OR IGNORE INTO memberships VALUES(?,?,0)",
                    params![project, id],
                )?;
            }
            if needs {
                tx.execute("DELETE FROM asset_fts WHERE rowid=?", [row])?;
                if e.origin != "bundle"
                    && text(&e.path)
                    && let Ok(f) = fs::File::open(&e.path)
                {
                    let mut buf = Vec::new();
                    if f.take(256 * 1024).read_to_end(&mut buf).is_ok() {
                        body(&tx, row, &String::from_utf8_lossy(&buf))?;
                    }
                }
            }
        }
        tx.execute(
            "DELETE FROM asset_fts WHERE rowid IN(SELECT rowid FROM assets WHERE present=0)",
            [],
        )?;
        tx.execute(
            "UPDATE assets SET indexed=0 WHERE present=0 AND indexed=1",
            [],
        )?;
        tx.commit()?;
        Ok(roots)
    }

    pub fn watch(self: Arc<Self>, app: AppHandle) {
        std::thread::spawn(move || {
            let (tx, rx) = mpsc::sync_channel(1);
            let wake = tx.clone();
            use tauri::Listener;
            app.listen("research:rescan", move |_| {
                let _ = wake.try_send(());
            });
            let watcher =
                notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
                    if let Ok(e) = event
                        && !e.kind.is_access()
                        && e.paths.iter().any(|p| allowed(p))
                    {
                        let _ = tx.try_send(());
                    }
                });
            let mut watcher = watcher.ok();
            let mut watched: HashSet<PathBuf> = HashSet::new();
            loop {
                match self.scan() {
                    Ok(roots) => {
                        let roots: HashSet<_> = roots.into_iter().collect();
                        if let Some(w) = &mut watcher {
                            for old in watched.difference(&roots) {
                                let _ = w.unwatch(old);
                            }
                            watched.retain(|p| roots.contains(p));
                            for p in roots {
                                if !watched.contains(&p)
                                    && w.watch(&p, RecursiveMode::Recursive).is_ok()
                                {
                                    watched.insert(p);
                                }
                            }
                        }
                        let _ = app.emit("research:changed", ());
                    }
                    Err(e) => {
                        let _ = app.emit("research:error", e.to_string());
                    }
                }
                if rx
                    .recv_timeout(Duration::from_secs(if watcher.is_some() {
                        300
                    } else {
                        30
                    }))
                    .is_ok()
                {
                    std::thread::sleep(Duration::from_millis(500));
                    while rx.try_recv().is_ok() {}
                }
            }
        });
    }
}
