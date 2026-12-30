// Discover only files already admitted by the research inventory. Never run TeX during discovery.
use super::*;
use crate::research::Library;

#[derive(Default, Clone)]
pub(super) struct Hints {
    entry: bool,
    inputs: Vec<String>,
    root: Option<String>,
}
pub(super) type Cache = HashMap<PathBuf, (SystemTime, u64, Hints)>;
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Manuscript {
    project: String,
    path: PathBuf,
    root: PathBuf,
    title: String,
    external: Option<String>,
    members: Vec<PathBuf>,
}
fn parse(text: &str) -> Hints {
    let mut result = Hints::default();
    let mut source = String::new();
    for line in text.lines() {
        if let Some(comment) = line.trim_start().strip_prefix('%') {
            if let Some((key, value)) = comment.split_once('=')
                && key
                    .split_whitespace()
                    .collect::<String>()
                    .eq_ignore_ascii_case("!texroot")
            {
                result.root = Some(value.trim().trim_matches('"').to_owned());
            }
            continue;
        }
        let line = line.split('%').next().unwrap_or_default();
        source.push_str(line);
        source.push(' ');
    }
    for part in source.split('\\').skip(1) {
        let cmd = part
            .split(|c: char| !c.is_ascii_alphabetic())
            .next()
            .unwrap_or_default();
        let rest = part[cmd.len()..].trim_start();
        if cmd == "documentclass" && rest.starts_with(['[', '{'])
            || cmd == "begin" && rest.starts_with("{document}")
        {
            result.entry = true
        }
        if matches!(cmd, "input" | "include") {
            let raw = if let Some(s) = rest.strip_prefix('{') {
                s.split_once('}').map(|v| v.0)
            } else {
                rest.split_whitespace().next()
            };
            if let Some(s) = raw
                && !s.is_empty()
                && !s.contains(['#', '{', '}'])
            {
                result.inputs.push(s.trim().to_owned())
            }
        }
    }
    result
}
fn link(base: &Path, value: &str, files: &Cache) -> Option<PathBuf> {
    let mut path = base.to_path_buf();
    let mut target = PathBuf::from(value);
    if target.extension().is_none() {
        target.set_extension("tex");
    }
    for part in target.components() {
        match part {
            Component::Normal(name) => path.push(name),
            Component::CurDir => (),
            Component::ParentDir if path.pop() => (),
            _ => return None,
        }
    }
    files.contains_key(&path).then_some(path)
}
fn read_hints(path: &Path, cache: &mut Cache) -> bool {
    let Ok(meta) = path.symlink_metadata() else {
        return false;
    };
    if !meta.is_file()
        || meta.len() > MAX_TEXT_FILE_BYTES
        || path.canonicalize().ok().as_deref() != Some(path)
    {
        return false;
    }
    let Ok(time) = meta.modified() else {
        return false;
    };
    if cache
        .get(path)
        .is_some_and(|(t, size, _)| *t == time && *size == meta.len())
    {
        return true;
    }
    let Ok(text) = fs::read_to_string(path) else {
        return false;
    };
    cache.insert(path.into(), (time, meta.len(), parse(&text)));
    true
}

pub(super) fn is_entry(path: &Path) -> bool {
    let mut hints = Cache::new();
    read_hints(path, &mut hints) && hints[path].2.entry
}

impl LatexManager {
    pub(super) fn register_entry(
        &self,
        root: &Path,
        entry: &str,
    ) -> Result<StoredProject, BridgeError> {
        let _guard = self.registration.lock().unwrap_or_else(|e| e.into_inner());
        let root = root
            .canonicalize()
            .map_err(|e| BridgeError::new("invalid_latex_folder", e.to_string()))?;
        let rel = validate_user_relative_path(entry)?;
        let file = safe_existing_path(&root, &rel)?;
        if file != root.join(&rel)
            || !file.is_file()
            || !file
                .extension()
                .is_some_and(|v| v.eq_ignore_ascii_case("tex"))
        {
            return Err(BridgeError::new(
                "invalid_latex_path",
                "请选择工程内的 .tex 主文件",
            ));
        }
        for p in self.list_project_metas()? {
            if self
                .project_dir_for_meta(&p)
                .is_ok_and(|dir| dir.join(&p.main_file) == file)
            {
                return Ok(p);
            }
        }
        let stem = file.file_stem().unwrap_or_default().to_string_lossy();
        let name = if stem.eq_ignore_ascii_case("main") {
            root.file_name().unwrap_or_default().to_string_lossy()
        } else {
            stem
        };
        let mut p = StoredProject {
            id: Uuid::new_v4().simple().to_string(),
            name: validate_project_name(&name)?,
            template: "folder".into(),
            main_file: wire_path(&rel),
            updated_at: now_millis(),
            root_path: Some(path_to_string(&root)?),
        };
        self.save_meta(&mut p)?;
        Ok(p)
    }
    fn discover(
        &self,
        rows: Vec<(String, PathBuf, PathBuf)>,
    ) -> Result<Vec<Manuscript>, BridgeError> {
        let mut registered = HashMap::new();
        for p in self.list_project_metas()? {
            if let Ok(dir) = self.project_dir_for_meta(&p) {
                registered.insert(dir.join(&p.main_file), (dir, p));
            }
        }
        let mut cache = self.hints.lock().unwrap_or_else(|e| e.into_inner());
        let mut projects: BTreeMap<String, HashSet<PathBuf>> = BTreeMap::new();
        let mut live = HashSet::new();
        for (project, base, path) in rows {
            if path.starts_with(base) && read_hints(&path, &mut cache) {
                projects.entry(project).or_default().insert(path.clone());
                live.insert(path);
            }
        }
        cache.retain(|path, _| live.contains(path));
        let mut out = vec![];
        for (project, files) in projects {
            let mut entries = BTreeMap::<PathBuf, Vec<PathBuf>>::new();
            for file in &files {
                let h = &cache[file].2;
                if h.entry || registered.contains_key(file) {
                    entries.entry(file.clone()).or_default();
                }
                if let Some(root) = h
                    .root
                    .as_ref()
                    .and_then(|r| link(file.parent().unwrap(), r, &cache))
                    && files.contains(&root)
                    && file.starts_with(root.parent().unwrap())
                {
                    entries.entry(root).or_default().push(file.clone());
                }
            }
            for (path, mut queue) in entries {
                let registered = registered.get(&path);
                let root = registered
                    .map(|r| r.0.clone())
                    .unwrap_or_else(|| path.parent().unwrap().to_owned());
                let stem = path.file_stem().unwrap_or_default().to_string_lossy();
                let title = registered.map(|r| r.1.name.clone()).unwrap_or_else(|| {
                    if stem.eq_ignore_ascii_case("main") {
                        root.file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .into_owned()
                    } else {
                        stem.into_owned()
                    }
                });
                let mut seen = HashSet::new();
                queue.push(path.clone());
                while let Some(item) = queue.pop() {
                    if !seen.insert(item.clone()) {
                        continue;
                    }
                    for dep in &cache[&item].2.inputs {
                        if let Some(child) = link(&root, dep, &cache)
                            .or_else(|| link(item.parent().unwrap(), dep, &cache))
                            && files.contains(&child)
                            && child.starts_with(&root)
                        {
                            queue.push(child)
                        }
                    }
                }
                out.push(Manuscript {
                    project: project.clone(),
                    path,
                    root,
                    title,
                    external: registered.map(|r| r.1.id.clone()),
                    members: seen.into_iter().collect(),
                });
            }
        }
        Ok(out)
    }
}

#[tauri::command]
pub async fn manuscript_catalog(
    manager: State<'_, Arc<LatexManager>>,
    library: State<'_, Arc<Library>>,
) -> Result<Vec<Manuscript>, String> {
    let manager = manager.inner().clone();
    let lib = library.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let rows = lib.tex_inventory()?;
        manager.discover(rows).map_err(|e| e.message)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn open_manuscript(
    manager: State<'_, Arc<LatexManager>>,
    root: String,
    entry: String,
) -> Result<LatexProjectSummary, BridgeError> {
    manager.summary(manager.register_entry(Path::new(&root), &entry)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn folder_reopens_legacy_metadata_and_ignores_missing_or_dynamic_inputs() {
        let tmp = std::env::temp_dir()
            .canonicalize()
            .unwrap()
            .join(Uuid::new_v4().to_string());
        let root = tmp.join("论文");
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("a.tex"), "% chapter").unwrap();
        fs::write(
            root.join("z.tex"),
            r"\documentclass{article}\input{\chapter}",
        )
        .unwrap();
        let m = LatexManager::new(&tmp).unwrap();
        let existing = m.open_project_folder(root.to_str().unwrap()).unwrap();
        assert_eq!(existing.main_file, "z.tex");
        let legacy = m.metadata_dir(&existing.id).unwrap().join("project.json");
        let baseline = fs::read(&legacy).unwrap();
        let m = LatexManager::new(&tmp).unwrap();
        let rows = ["a.tex", "z.tex"]
            .map(|file| ("p".to_owned(), root.clone(), root.join(file)))
            .to_vec();
        assert_eq!(m.discover(rows.clone()).unwrap()[0].members.len(), 1);
        assert_eq!(m.register_entry(&root, "z.tex").unwrap().id, existing.id);
        assert_eq!(fs::read(&legacy).unwrap(), baseline);
        fs::remove_file(root.join("z.tex")).unwrap();
        assert!(m.discover(rows).unwrap().is_empty());
        assert!(m.register_entry(&root, "z.tex").is_err());
        fs::remove_dir_all(tmp).unwrap();
    }
    #[test]
    fn two_entries_share_chapters_without_sharing_builds() {
        let tmp = std::env::temp_dir()
            .canonicalize()
            .unwrap()
            .join(Uuid::new_v4().to_string());
        let root = tmp.join("论文");
        fs::create_dir_all(root.join("s")).unwrap();
        let m = LatexManager::new(&tmp.join("home")).unwrap();
        let rows = [
            ("main.tex", "\\documentclass{article}\\input{s/a}"),
            ("second.tex", "\\begin{document}\\include{s/a}"),
            ("s/a.tex", "\\input{b}"),
            ("s/b.tex", "\\input{a}"),
            ("s/c.tex", "% !TeX root = ../main.tex"),
            ("unused.tex", "% \\documentclass{article}"),
        ]
        .map(|(f, s)| {
            fs::write(root.join(f), s).unwrap();
            ("p".into(), root.clone(), root.join(f))
        })
        .to_vec();
        let found = m.discover(rows.clone()).unwrap();
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].members.len(), 4);
        assert_eq!(found[1].members.len(), 3);
        assert!(m.list_project_metas().unwrap().is_empty());
        let a = m.open_project_folder(root.to_str().unwrap()).unwrap();
        assert_eq!(a.id, m.register_entry(&root, "main.tex").unwrap().id);
        let b = m.register_entry(&root, "second.tex").unwrap();
        assert_ne!(a.id, b.id);
        assert!(m.register_entry(&root, "../main.tex").is_err());
        let dir = m.metadata_dir(&a.id).unwrap().join(".build");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(PREVIEW_PDF_NAME), "A").unwrap();
        assert!(m.build_project_payload(&a.id).unwrap().pdf_path.is_some());
        assert!(m.build_project_payload(&b.id).unwrap().pdf_path.is_none());
        fs::write(root.join("unused.tex"), "\\documentclass{article}").unwrap();
        assert_eq!(m.discover(rows).unwrap().len(), 3);
        fs::remove_dir_all(tmp).unwrap();
    }
}
