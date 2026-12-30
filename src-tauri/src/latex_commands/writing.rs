use super::*;

pub(super) fn tex_literal(name: &str) -> String {
    let mut result = String::new();
    for c in name.chars() {
        match c {
            '\\' => result.push_str("\\textbackslash{}"),
            '~' => result.push_str("\\textasciitilde{}"),
            '^' => result.push_str("\\textasciicircum{}"),
            '#' | '$' | '%' | '&' | '_' | '{' | '}' => {
                result.push('\\');
                result.push(c);
            }
            _ => result.push(c),
        }
    }
    result
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    #[serde(flatten)]
    paper: LatexProjectSummary,
    available: bool,
    preview: bool,
}

impl LatexManager {
    fn entries(&self) -> Result<Vec<Entry>, BridgeError> {
        let mut rows = vec![];
        for p in self.list_project_metas()? {
            let Ok(dir) = self.metadata_dir(&p.id) else {
                continue;
            };
            let root = self.project_dir_for_meta(&p).ok();
            let available = root.as_ref().is_some_and(|r| {
                safe_existing_path(r, Path::new(&p.main_file)).is_ok_and(|f| f.is_file())
            });
            let root_path = root
                .map(|r| r.to_string_lossy().into_owned())
                .or_else(|| p.root_path.clone())
                .unwrap_or_default();
            rows.push(Entry {
                available,
                preview: current_preview_path(&dir).is_some(),
                paper: LatexProjectSummary {
                    id: p.id,
                    name: p.name,
                    template: p.template,
                    main_file: p.main_file,
                    updated_at: p.updated_at,
                    root_path,
                    is_external: p.root_path.is_some(),
                },
            });
        }
        Ok(rows)
    }
    fn version_dir(&self, id: &str) -> Result<PathBuf, BridgeError> {
        self.load_meta(id)?;
        Ok(self
            .projects_dir
            .parent()
            .unwrap()
            .join("chapter_versions")
            .join(id))
    }
}

#[tauri::command]
pub async fn writing_catalog(manager: State<'_, Arc<LatexManager>>) -> Result<Vec<Entry>, String> {
    let m = manager.inner().clone();
    tauri::async_runtime::spawn_blocking(move || m.entries().map_err(|e| e.message))
        .await
        .map_err(|e| e.to_string())?
}

// Keep named source versions outside the paper, including for managed papers.
#[derive(Serialize, Deserialize)]
pub struct Version {
    id: String,
    name: String,
    path: String,
    time: u64,
}
fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

fn snapshot(
    m: &LatexManager,
    project: &str,
    path: &str,
    name: &str,
    expected: &str,
) -> Result<Version, String> {
    let _guard = m.registration.lock().unwrap_or_else(|e| e.into_inner());
    let relative = validate_user_relative_path(path).map_err(|e| e.message)?;
    ensure_text_extension(&relative).map_err(|e| e.message)?;
    let root = m.project_dir(project).map_err(|e| e.message)?;
    let file = safe_existing_path(&root, &relative).map_err(|e| e.message)?;
    if expected.len() as u64 > MAX_TEXT_FILE_BYTES
        || file.metadata().map_err(err)?.len() > MAX_TEXT_FILE_BYTES
        || fs::read_to_string(file).map_err(err)? != expected
    {
        return Err("文件已更改，请重新载入后再保存版本".into());
    }
    let dir = m.version_dir(project).map_err(|e| e.message)?;
    fs::create_dir_all(&dir).map_err(err)?;
    let v = Version {
        id: Uuid::new_v4().simple().to_string(),
        name: name.trim().chars().take(100).collect(),
        path: wire_path(&relative),
        time: now_millis(),
    };
    let content = dir.join(format!("{}.txt", v.id));
    fs::write(&content, expected).map_err(err)?;
    fs::write(
        dir.join(format!("{}.json", v.id)),
        serde_json::to_vec(&v).map_err(err)?,
    )
    .map_err(err)?;
    Ok(v)
}
#[tauri::command]
pub fn save_chapter_version(
    manager: State<'_, Arc<LatexManager>>,
    project_id: String,
    path: String,
    name: String,
    expected: String,
) -> Result<Version, String> {
    snapshot(&manager, &project_id, &path, &name, &expected)
}
#[tauri::command]
pub fn chapter_versions(
    manager: State<'_, Arc<LatexManager>>,
    project_id: String,
    path: String,
) -> Result<Vec<Version>, String> {
    let dir = manager.version_dir(&project_id).map_err(|e| e.message)?;
    if !dir.exists() {
        return Ok(vec![]);
    }
    let mut versions = vec![];
    for f in fs::read_dir(dir).map_err(err)? {
        let p = f.map_err(err)?.path();
        if p.extension().is_some_and(|e| e == "json") {
            let v: Version = serde_json::from_slice(&fs::read(p).map_err(err)?).map_err(err)?;
            if v.path == path {
                versions.push(v)
            }
        }
    }
    versions.sort_by_key(|v| std::cmp::Reverse(v.time));
    Ok(versions)
}
#[tauri::command]
pub fn read_chapter_version(
    manager: State<'_, Arc<LatexManager>>,
    project_id: String,
    id: String,
) -> Result<String, String> {
    let id = Uuid::parse_str(&id).map_err(err)?.simple();
    let path = manager
        .version_dir(&project_id)
        .map_err(|e| e.message)?
        .join(format!("{id}.txt"));
    fs::read_to_string(path).map_err(err)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn catalog_does_not_seed_or_hide_missing_papers_and_snapshots_check_disk() {
        let tmp = std::env::temp_dir().join(Uuid::new_v4().to_string());
        let m = LatexManager::new(&tmp).unwrap();
        assert!(m.entries().unwrap().is_empty());
        let p = m
            .create_project_internal("A & B", "thesis", Some(tmp.to_str().unwrap()))
            .unwrap();
        let path = m.project_dir(&p.id).unwrap().join("main.tex");
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains(r"\tableofcontents") && text.contains(r"A \& B"));
        assert!(snapshot(&m, &p.id, "main.tex", "初稿", "old").is_err());
        let v = snapshot(&m, &p.id, "main.tex", "初稿", &text).unwrap();
        assert_eq!(
            fs::read_to_string(m.version_dir(&p.id).unwrap().join(format!("{}.txt", v.id)))
                .unwrap(),
            text
        );
        fs::remove_file(path).unwrap();
        let a = m.entries().unwrap();
        assert_eq!(a.len(), 1);
        assert!(!a[0].available);
        fs::remove_dir_all(tmp).unwrap();
    }
}
