use super::*;

fn error(e: impl std::fmt::Display) -> BridgeError {
    BridgeError::new("latex_storage", e.to_string())
}

// Stage next to the destination so the final rename never crosses filesystems.
pub(super) fn replace<T>(
    path: &Path,
    write: impl FnOnce(&mut File) -> Result<T, BridgeError>,
) -> Result<T, BridgeError> {
    let parent = path.parent().ok_or_else(|| error("目标路径无效"))?;
    let old = match path.symlink_metadata() {
        Ok(m) if m.is_file() && !m.permissions().readonly() => Some(m.permissions()),
        Ok(_) => return Err(error("目标为只读文件、链接或目录")),
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => return Err(error(e)),
    };
    let tmp = parent.join(format!(".scibento-{}.tmp", Uuid::new_v4()));
    let mut opts = fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut file = opts.open(&tmp).map_err(error)?;
    let result = (|| {
        let value = write(&mut file)?;
        if let Some(mode) = old {
            file.set_permissions(mode).map_err(error)?;
        }
        file.sync_all().map_err(error)?;
        drop(file);
        fs::rename(&tmp, path).map_err(error)?;
        #[cfg(unix)]
        if let Ok(dir) = File::open(parent) {
            let _ = dir.sync_all();
        }
        Ok(value)
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}
pub(super) fn atomic(path: &Path, data: &[u8]) -> Result<(), BridgeError> {
    replace(path, |file| file.write_all(data).map_err(error))
}
pub(super) fn copy(from: &Path, to: &Path) -> Result<(), BridgeError> {
    let mut src = File::open(from).map_err(error)?;
    replace(to, |out| {
        io::copy(&mut src, out).map_err(error)?;
        Ok(())
    })
}
pub(super) fn fingerprint(root: &Path, main: &str) -> Result<String, BridgeError> {
    let mut hash = Sha256::new();
    hash.update(main);
    for entry in walkdir::WalkDir::new(root)
        .sort_by_file_name()
        .into_iter()
        .filter_entry(|e| super::review::included(e))
    {
        let entry = entry.map_err(error)?;
        if !entry.file_type().is_file() {
            continue;
        }
        let rel = entry.path().strip_prefix(root).map_err(error)?;
        if rel == Path::new("project.json") || !is_importable_extension(rel) {
            continue;
        }
        hash.update(wire_path(rel));
        let mut file = File::open(entry.path()).map_err(error)?;
        let mut digest = Sha256::new();
        let mut buf = [0u8; 65536];
        loop {
            let n = file.read(&mut buf).map_err(error)?;
            if n == 0 {
                break;
            }
            digest.update(&buf[..n]);
        }
        hash.update(digest.finalize());
    }
    Ok(hex::encode(hash.finalize()))
}
fn fresh(m: &LatexManager, id: &str) -> Result<bool, BridgeError> {
    let dir = m.metadata_dir(id)?.join(".build");
    let Ok(stamp) = fs::read_to_string(dir.join("preview.source")) else {
        return Ok(false);
    };
    let p = m.load_meta(id)?;
    Ok(dir.join(PREVIEW_PDF_NAME).is_file()
        && stamp == fingerprint(&m.project_dir_for_meta(&p)?, &p.main_file)?)
}
#[tauri::command]
pub async fn paper_pdf(
    manager: State<'_, Arc<LatexManager>>,
    project_id: String,
    destination: Option<String>,
) -> Result<bool, BridgeError> {
    let m = manager.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = m.registration.lock().unwrap_or_else(|e| e.into_inner());
        if !fresh(&m, &project_id)? {
            return Ok(false);
        }
        if let Some(path) = destination {
            let path = Path::new(&path);
            let dir = m.metadata_dir(&project_id)?.join(".build");
            if !path.is_absolute()
                || !has_extension(path, "pdf")
                || path
                    .parent()
                    .unwrap()
                    .canonicalize()
                    .map_err(error)?
                    .starts_with(&dir)
            {
                return Err(error("请选择编译目录以外的 PDF 文件"));
            }
            copy(&dir.join(PREVIEW_PDF_NAME), path)?;
        }
        Ok(true)
    })
    .await
    .map_err(error)?
}
#[tauri::command]
pub fn relocate_paper(
    manager: State<'_, Arc<LatexManager>>,
    project_id: String,
    main: String,
) -> Result<LatexProjectSummary, BridgeError> {
    relocate(&manager, project_id, main)
}
fn relocate(
    manager: &LatexManager,
    project_id: String,
    main: String,
) -> Result<LatexProjectSummary, BridgeError> {
    let _lock = manager
        .registration
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let mut p = manager.load_meta(&project_id)?;
    if p.root_path.is_none() {
        return Err(error("内置论文请从备份恢复"));
    }
    if manager
        .project_dir_for_meta(&p)
        .is_ok_and(|r| r.join(&p.main_file).is_file())
    {
        return Err(error("原论文仍存在，请直接打开"));
    }
    let file = Path::new(&main).canonicalize().map_err(error)?;
    if !has_extension(&file, "tex") || !file.is_file() {
        return Err(error("请选择 .tex 主文件"));
    }
    for other in manager.list_project_metas()? {
        if other.id != project_id
            && manager
                .project_dir_for_meta(&other)
                .is_ok_and(|r| r.join(other.main_file) == file)
        {
            return Err(error("此论文已在列表中"));
        }
    }
    let root = if file.ends_with(&p.main_file) {
        file.ancestors()
            .nth(Path::new(&p.main_file).components().count())
    } else {
        file.parent()
    }
    .ok_or_else(|| error("目录无效"))?;
    if root.parent().is_none() || root.starts_with(&manager.projects_dir) {
        return Err(error("请选择外部论文目录"));
    }
    p.main_file = wire_path(&file.strip_prefix(root).map_err(error)?);
    validate_user_relative_path(&p.main_file)?;
    p.root_path = Some(path_to_string(root)?);
    let dir = manager.metadata_dir(&project_id)?.join(".build");
    for name in ["preview.source", PREVIEW_PDF_NAME, PREVIEW_SYNCTEX_NAME] {
        if dir.join(name).exists() {
            fs::remove_file(dir.join(name)).map_err(error)?;
        }
    }
    manager.save_meta(&mut p)?;
    manager.summary(p)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn partial_write_does_not_truncate_destination() {
        let path = std::env::temp_dir().join(Uuid::new_v4().to_string());
        fs::write(&path, b"old").unwrap();
        let r: Result<(), _> = replace(&path, |file| {
            file.write_all(b"partial").unwrap();
            Err(error("no space"))
        });
        assert!(r.is_err());
        assert_eq!(fs::read(&path).unwrap(), b"old");
        fs::remove_file(path).unwrap();
    }
}
#[cfg(test)]
mod integration {
    use super::*;
    #[test]
    fn moved_folder_recovers_id_and_archive_rejects_unsafe_exports() {
        let tmp = std::env::temp_dir()
            .canonicalize()
            .unwrap()
            .join(Uuid::new_v4().to_string());
        let m = LatexManager::new(&tmp.join("app")).unwrap();
        let root = tmp.join("old");
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("main.tex"), "source").unwrap();
        let id = m.register_entry(&root, "main.tex").unwrap().id;
        let next = tmp.join("new");
        fs::rename(root, &next).unwrap();
        let p = relocate(
            &m,
            id.clone(),
            path_to_string(&next.join("main.tex")).unwrap(),
        )
        .unwrap();
        assert_eq!(p.id, id);
        let zip = tmp.join("backup.zip");
        fs::write(next.join("data.yaml"), "day: 12").unwrap();
        export_project_to_path(&m, &id, zip.to_str().unwrap()).unwrap();
        let imported = import_project_from_archive(&m, zip.to_str().unwrap(), None).unwrap();
        assert_eq!(
            fs::read(m.project_dir(&imported.id).unwrap().join("data.yaml")).unwrap(),
            b"day: 12"
        );
        let prev = fs::read(&zip).unwrap();
        assert!(export_project_to_path(&m, &id, next.join("loop.zip").to_str().unwrap()).is_err());
        fs::write(next.join("unknown.unknown"), "data").unwrap();
        assert!(export_project_to_path(&m, &id, zip.to_str().unwrap()).is_err());
        assert_eq!(prev, fs::read(&zip).unwrap());
        let before = fingerprint(&next, "main.tex").unwrap();
        fs::write(next.join("main.tex"), "SOURCE").unwrap();
        assert_ne!(before, fingerprint(&next, "main.tex").unwrap());
        fs::remove_dir_all(tmp).unwrap();
    }
}
