pub mod manuscripts;
pub mod review;
pub mod safety;
pub mod writing;
use std::{
    collections::{BTreeMap, HashMap, HashSet, VecDeque},
    fs::{self, File},
    io::{self, Read, Write},
    path::{Component, Path, PathBuf},
    process::Command,
    sync::{
        Arc, Mutex as StdMutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use flate2::read::GzDecoder;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tauri::{AppHandle, Emitter, State};
use tauri_plugin_shell::{
    ShellExt,
    process::{CommandChild, CommandEvent},
};
use tokio::time::timeout;
use uuid::Uuid;
use zip::{CompressionMethod, ZipArchive, ZipWriter, write::SimpleFileOptions};

use crate::{
    agent::{AgentRouter, BridgeError, PermissionMode, RunTurnRequest},
    translation::extract_assistant_text,
};

const PROJECTS_DIR_NAME: &str = "latex_projects";
const PREVIEW_PDF_NAME: &str = "preview.pdf";
const PREVIEW_SYNCTEX_NAME: &str = "preview.synctex.gz";
const MAX_TEXT_FILE_BYTES: u64 = 5 * 1024 * 1024;
const MAX_ASSET_BYTES: u64 = 100 * 1024 * 1024;
const MAX_INLINE_ASSET_BYTES: usize = 50 * 1024 * 1024;
const MAX_ARCHIVE_BYTES: u64 = 200 * 1024 * 1024;
const MAX_ARCHIVE_ENTRIES: usize = 2000;
const MAX_LOG_LINES: usize = 2000;
const LARGE_LATEX_IMAGE_BYTES: u64 = 10 * 1024 * 1024;
const MAX_SCANNED_IMAGE_ENTRIES: usize = 4000;
const MAX_REPORTED_LARGE_IMAGES: usize = 20;
const BUILD_TIMEOUT: Duration = Duration::from_secs(900);
const EVENT_BUILD_PROGRESS: &str = "latex:build_progress";

const TEXT_EXTENSIONS: &[&str] = &["tex", "bib", "cls", "sty", "bst", "txt", "md"];
const ASSET_EXTENSIONS: &[&str] = &["png", "jpg", "jpeg", "pdf", "eps"];
const RASTER_IMAGE_EXTENSIONS: &[&str] =
    &["png", "jpg", "jpeg", "webp", "bmp", "tif", "tiff", "gif"];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredProject {
    id: String,
    name: String,
    template: String,
    main_file: String,
    updated_at: u64,
    #[serde(default)]
    root_path: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LatexProjectSummary {
    main_file: String,
    id: String,
    name: String,
    template: String,
    updated_at: u64,
    root_path: String,
    is_external: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LatexFileNode {
    path: String,
    name: String,
    kind: String,
    children: Vec<LatexFileNode>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LatexProject {
    id: String,
    name: String,
    template: String,
    main_file: String,
    updated_at: u64,
    root_path: String,
    is_external: bool,
    files: Vec<LatexFileNode>,
    pdf_path: Option<String>,
    last_compiled_at: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LatexEntryMutation {
    paths: Vec<String>,
    updated_references: usize,
}

#[derive(Debug, Clone)]
struct ReferenceRewrite {
    old_path: String,
    new_path: String,
    is_directory: bool,
}

#[derive(Debug, Clone)]
struct RemovedReference {
    path: String,
    is_directory: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LatexCompileRequest {
    project_id: String,
    main_file: String,
    #[serde(default)]
    offline: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LatexDiagnostic {
    severity: String,
    file: Option<String>,
    line: Option<u32>,
    message: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LatexBuildResult {
    success: bool,
    cancelled: bool,
    exit_code: Option<i32>,
    pdf_path: Option<String>,
    diagnostics: Vec<LatexDiagnostic>,
    log: Vec<String>,
    duration_ms: u64,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LatexCompletionContext {
    citations: Vec<String>,
    labels: Vec<String>,
    assets: Vec<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LatexForwardSync {
    page: u32,
    x: f64,
    y: f64,
    line: u32,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LatexReverseSync {
    path: String,
    line: u32,
    x: f64,
    y: f64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LatexEditRequest {
    project_id: String,
    path: String,
    start_line: u32,
    end_line: u32,
    selected_text: String,
    instruction: String,
    #[serde(default)]
    permission_mode: PermissionMode,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LatexEditProposal {
    path: String,
    start_line: u32,
    end_line: u32,
    original: String,
    replacement: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LatexCompileFixRequest {
    project_id: String,
    main_file: String,
    diagnostics: Vec<LatexDiagnostic>,
    log: Vec<String>,
    #[serde(default)]
    permission_mode: PermissionMode,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LatexCompileFixProposal {
    summary: String,
    edits: Vec<LatexEditProposal>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LatexChatRequest {
    project_id: String,
    #[serde(default)]
    thread_id: Option<String>,
    message: String,
    #[serde(default)]
    permission_mode: PermissionMode,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LatexChatResponse {
    thread_id: String,
    status: String,
    answer: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct LatexBuildProgress {
    project_id: String,
    line: String,
}

struct ActiveBuild {
    build_id: String,
    child: CommandChild,
    cancelled: Arc<AtomicBool>,
}

pub struct LatexManager {
    projects_dir: PathBuf,
    cache_dir: PathBuf,
    registration: StdMutex<()>,
    hints: StdMutex<manuscripts::Cache>,
    building: StdMutex<HashSet<String>>,
    active: StdMutex<HashMap<String, ActiveBuild>>,
}

impl LatexManager {
    pub fn new(app_data_dir: &Path) -> Result<Self, BridgeError> {
        let projects_dir = app_data_dir.join(PROJECTS_DIR_NAME);
        let cache_dir = app_data_dir.join("cache").join("tectonic");
        for directory in [&projects_dir, &cache_dir] {
            fs::create_dir_all(directory).map_err(|error| {
                BridgeError::new(
                    "latex_filesystem_error",
                    format!("无法创建 {}：{error}", directory.display()),
                )
            })?;
        }
        Ok(Self {
            projects_dir,
            cache_dir,
            registration: StdMutex::new(()),
            hints: StdMutex::new(HashMap::new()),
            building: StdMutex::new(HashSet::new()),
            active: StdMutex::new(HashMap::new()),
        })
    }

    fn metadata_dir(&self, project_id: &str) -> Result<PathBuf, BridgeError> {
        validate_project_id(project_id)?;
        Ok(self.projects_dir.join(project_id))
    }

    fn project_dir_for_meta(&self, project: &StoredProject) -> Result<PathBuf, BridgeError> {
        let Some(root_path) = project.root_path.as_deref() else {
            return self.metadata_dir(&project.id);
        };
        let root = fs::canonicalize(root_path).map_err(|error| {
            BridgeError::new(
                "latex_project_missing",
                format!("找不到项目文件夹 {}：{error}", root_path),
            )
        })?;
        if !root.is_dir() {
            return Err(BridgeError::new(
                "latex_project_missing",
                "项目路径不是文件夹",
            ));
        }
        Ok(root)
    }

    fn protect_other_entries(&self, id: &str, path: &Path) -> Result<(), BridgeError> {
        if self.list_project_metas()?.into_iter().any(|p| {
            p.id != id
                && self
                    .project_dir_for_meta(&p)
                    .is_ok_and(|root| root.join(&p.main_file).starts_with(path))
        }) {
            return Err(BridgeError::new(
                "latex_main_file_protected",
                "此路径包含另一篇论文的主文件",
            ));
        }
        Ok(())
    }
    fn project_dir(&self, project_id: &str) -> Result<PathBuf, BridgeError> {
        let project = self.load_meta(project_id)?;
        self.project_dir_for_meta(&project)
    }

    fn load_meta(&self, project_id: &str) -> Result<StoredProject, BridgeError> {
        let directory = self.metadata_dir(project_id)?;
        read_project_meta(&directory)
    }

    fn save_meta(&self, project: &mut StoredProject) -> Result<(), BridgeError> {
        project.updated_at = now_millis();
        let directory = self.metadata_dir(&project.id)?;
        fs::create_dir_all(&directory).map_err(|error| {
            BridgeError::new(
                "latex_filesystem_error",
                format!("无法创建项目元数据目录：{error}"),
            )
        })?;
        let bytes = serde_json::to_vec_pretty(project)
            .map_err(|error| BridgeError::new("latex_meta_error", error.to_string()))?;
        safety::atomic(&directory.join("project.json"), &bytes).map_err(|error| {
            BridgeError::new(
                "latex_filesystem_error",
                format!("无法写入项目元数据：{error}"),
            )
        })
    }

    fn summary(&self, project: StoredProject) -> Result<LatexProjectSummary, BridgeError> {
        let root = self.project_dir_for_meta(&project)?;
        Ok(LatexProjectSummary {
            main_file: project.main_file,
            id: project.id,
            name: project.name,
            template: project.template,
            updated_at: project.updated_at,
            root_path: path_to_string(&root)?,
            is_external: project.root_path.is_some(),
        })
    }

    fn create_project_internal(
        &self,
        name: &str,
        template: &str,
        parent_path: Option<&str>,
    ) -> Result<StoredProject, BridgeError> {
        let name = validate_project_name(name)?;
        let template = validate_template(template)?;
        let id = Uuid::new_v4().simple().to_string();
        let (directory, root_path) = if let Some(parent_path) = parent_path {
            let parent = fs::canonicalize(parent_path.trim()).map_err(|error| {
                BridgeError::new(
                    "invalid_latex_location",
                    format!("无法打开项目保存位置：{error}"),
                )
            })?;
            if !parent.is_dir() {
                return Err(BridgeError::new(
                    "invalid_latex_location",
                    "项目保存位置不是文件夹",
                ));
            }
            let folder_name = safe_folder_name(&name)?;
            let directory = parent.join(folder_name);
            if directory.exists() {
                return Err(BridgeError::new(
                    "latex_path_exists",
                    "所选位置中已经存在同名文件夹",
                ));
            }
            fs::create_dir(&directory).map_err(|error| {
                BridgeError::new(
                    "latex_filesystem_error",
                    format!("无法创建项目文件夹：{error}"),
                )
            })?;
            let root = fs::canonicalize(&directory)
                .map_err(|error| BridgeError::new("latex_filesystem_error", error.to_string()))?;
            (directory, Some(path_to_string(&root)?))
        } else {
            let directory = self.metadata_dir(&id)?;
            (directory, None)
        };

        if let Err(error) = self.write_project_template(&directory, template, &name) {
            if root_path.is_some() {
                let _ = fs::remove_dir_all(&directory);
            }
            return Err(error);
        }

        let mut project = StoredProject {
            id,
            name,
            template: template.to_owned(),
            main_file: "main.tex".into(),
            updated_at: now_millis(),
            root_path,
        };
        if let Err(error) = self.save_meta(&mut project) {
            if project.root_path.is_some() {
                let _ = fs::remove_dir_all(&directory);
            }
            return Err(error);
        }
        Ok(project)
    }

    fn write_project_template(
        &self,
        directory: &Path,
        template: &str,
        name: &str,
    ) -> Result<(), BridgeError> {
        for child in ["sections", "figures", ".build"] {
            fs::create_dir_all(directory.join(child)).map_err(|error| {
                BridgeError::new(
                    "latex_filesystem_error",
                    format!("无法创建模板目录：{error}"),
                )
            })?;
        }

        let (main_source, section_intro, section_methods, references) = match template {
            "en_article" => (
                include_str!("../templates/latex-en-main.tex"),
                include_str!("../templates/latex-en-introduction.tex"),
                include_str!("../templates/latex-en-methods.tex"),
                include_str!("../templates/latex-en-references.bib"),
            ),
            _ => (
                include_str!("../templates/latex-zh-main.tex"),
                include_str!("../templates/latex-zh-introduction.tex"),
                include_str!("../templates/latex-zh-methods.tex"),
                include_str!("../templates/latex-zh-references.bib"),
            ),
        };
        let main_source = main_source.replace(
            if template == "en_article" {
                "Paper Title"
            } else {
                "论文标题"
            },
            &writing::tex_literal(name),
        );
        // Share the article class and fonts with the offline Chinese template.
        let main_source = if template == "thesis" {
            main_source
                .replacen("[UTF8,", "[titlepage,UTF8,", 1)
                .replace(r"\begin{document}", concat!(
                    r"\ctexset{section={name={第,章},number=\chinese{section},format=\centering\Large\bfseries}}",
                    "\n",r"\begin{document}"
                ))
                .replace(r"\maketitle", r"\maketitle
\pagestyle{plain}")
                .replace(r"\end{abstract}",r"\end{abstract}
\tableofcontents
\clearpage")
                .replace(r"\input{sections/methods}", r"\clearpage
\input{sections/methods}")
        } else {
            main_source
        };
        let (intro, methods) = (section_intro, section_methods);
        write_file(&directory.join("main.tex"), main_source.as_bytes())?;
        write_file(
            &directory.join("sections").join("introduction.tex"),
            intro.as_bytes(),
        )?;
        write_file(
            &directory.join("sections").join("methods.tex"),
            methods.as_bytes(),
        )?;
        write_file(&directory.join("references.bib"), references.as_bytes())
    }

    fn open_project_folder(&self, path: &str) -> Result<StoredProject, BridgeError> {
        let root = fs::canonicalize(path.trim()).map_err(|error| {
            BridgeError::new(
                "invalid_latex_folder",
                format!("无法打开所选文件夹：{error}"),
            )
        })?;
        if !root.is_dir() {
            return Err(BridgeError::new(
                "invalid_latex_folder",
                "所选路径不是文件夹",
            ));
        }
        let root_text = path_to_string(&root)?;
        let _guard = self.registration.lock().unwrap_or_else(|e| e.into_inner());
        let mut existing = self
            .list_project_metas()?
            .into_iter()
            .filter(|p| {
                self.project_dir_for_meta(p).is_ok_and(|dir| dir == root)
                    && safe_existing_path(&root, Path::new(&p.main_file)).is_ok_and(|f| f.is_file())
            })
            .collect::<Vec<_>>();
        existing.sort_by_key(|p| p.main_file != "main.tex");
        if let Some(p) = existing.into_iter().next() {
            return Ok(p);
        }
        let folder_meta = read_project_meta(&root).ok();
        let fallback_name = root
            .file_name()
            .and_then(|value| value.to_str())
            .filter(|value| !value.trim().is_empty())
            .unwrap_or("论文项目");
        let name = validate_project_name(
            folder_meta
                .as_ref()
                .map(|meta| meta.name.as_str())
                .unwrap_or(fallback_name),
        )?;
        let main_file = folder_meta
            .as_ref()
            .map(|meta| meta.main_file.clone())
            .filter(|path| validate_user_relative_path(path).is_ok())
            .filter(|path| {
                safe_existing_path(&root, Path::new(path)).is_ok_and(|value| value.is_file())
            })
            .or_else(|| {
                if root.join("main.tex").is_file() {
                    Some("main.tex".to_owned())
                } else {
                    first_tex_file(&root)
                }
            })
            .ok_or_else(|| {
                BridgeError::new(
                    "invalid_latex_folder",
                    "所选文件夹中没有找到可用的 .tex 主文件",
                )
            })?;
        let template = folder_meta
            .as_ref()
            .map(|meta| meta.template.as_str())
            .filter(|value| matches!(*value, "zh_article" | "en_article" | "thesis"))
            .unwrap_or("folder")
            .to_owned();
        let project = StoredProject {
            id: Uuid::new_v4().simple().to_string(),
            name,
            template,
            main_file,
            updated_at: now_millis(),
            root_path: Some(root_text),
        };
        let mut project = project;
        self.save_meta(&mut project)?;
        Ok(project)
    }

    fn ensure_default_project(&self) -> Result<(), BridgeError> {
        if self.list_project_metas()?.is_empty() {
            self.create_project_internal("我的论文", "zh_article", None)?;
        }
        Ok(())
    }

    fn list_project_metas(&self) -> Result<Vec<StoredProject>, BridgeError> {
        let entries = fs::read_dir(&self.projects_dir).map_err(|error| {
            BridgeError::new(
                "latex_filesystem_error",
                format!("无法读取项目列表：{error}"),
            )
        })?;
        let mut projects = Vec::new();
        for entry in entries.flatten() {
            if !entry.file_type().is_ok_and(|file_type| file_type.is_dir()) {
                continue;
            }
            if let Ok(project) = read_project_meta(&entry.path()) {
                projects.push(project);
            }
        }
        projects.sort_by_key(|project| std::cmp::Reverse(project.updated_at));
        Ok(projects)
    }

    fn build_project_payload(&self, project_id: &str) -> Result<LatexProject, BridgeError> {
        let project = self.load_meta(project_id)?;
        let directory = self.project_dir_for_meta(&project)?;
        let root_path = path_to_string(&directory)?;
        let files = read_file_tree(&directory, Path::new(""))?;
        let preview = self
            .metadata_dir(project_id)?
            .join(".build")
            .join(PREVIEW_PDF_NAME);
        let pdf_path = if preview.is_file() {
            fs::canonicalize(&preview)
                .ok()
                .and_then(|path| path.to_str().map(str::to_owned))
        } else {
            None
        };
        let last_compiled_at = preview.metadata().ok().and_then(|metadata| {
            metadata
                .modified()
                .ok()
                .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
                .map(|duration| duration.as_millis() as u64)
        });
        Ok(LatexProject {
            id: project.id,
            name: project.name,
            template: project.template,
            main_file: project.main_file,
            updated_at: project.updated_at,
            root_path,
            is_external: project.root_path.is_some(),
            files,
            pdf_path,
            last_compiled_at,
        })
    }

    pub fn cleanup_blocking(&self) {
        let mut active = self
            .active
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        for (_, build) in active.drain() {
            build.cancelled.store(true, Ordering::SeqCst);
            let _ = build.child.kill();
        }
    }
}

#[tauri::command]
pub fn list_latex_projects(
    manager: State<'_, Arc<LatexManager>>,
) -> Result<Vec<LatexProjectSummary>, BridgeError> {
    manager.ensure_default_project()?;
    manager
        .list_project_metas()?
        .into_iter()
        .map(|project| manager.summary(project))
        .collect()
}

#[tauri::command]
pub fn create_latex_project(
    manager: State<'_, Arc<LatexManager>>,
    name: String,
    template: String,
    parent_path: Option<String>,
) -> Result<LatexProjectSummary, BridgeError> {
    let project = manager.create_project_internal(&name, &template, parent_path.as_deref())?;
    manager.summary(project)
}

#[tauri::command]
pub fn open_latex_folder(
    manager: State<'_, Arc<LatexManager>>,
    path: String,
) -> Result<LatexProjectSummary, BridgeError> {
    let project = manager.open_project_folder(&path)?;
    manager.summary(project)
}

#[tauri::command]
pub fn open_latex_project_folder(
    manager: State<'_, Arc<LatexManager>>,
    project_id: String,
) -> Result<(), BridgeError> {
    let directory = manager.project_dir(&project_id)?;
    open_directory_in_file_manager(&directory)
}

#[tauri::command]
pub fn open_latex_project(
    manager: State<'_, Arc<LatexManager>>,
    project_id: String,
) -> Result<LatexProject, BridgeError> {
    manager.build_project_payload(&project_id)
}

#[tauri::command]
pub fn read_latex_file(
    manager: State<'_, Arc<LatexManager>>,
    project_id: String,
    path: String,
) -> Result<String, BridgeError> {
    let project_dir = manager.project_dir(&project_id)?;
    let relative = validate_user_relative_path(&path)?;
    ensure_text_extension(&relative)?;
    let absolute = safe_existing_path(&project_dir, &relative)?;
    let metadata = fs::metadata(&absolute).map_err(|error| {
        BridgeError::new("latex_file_error", format!("无法读取文件信息：{error}"))
    })?;
    if metadata.len() > MAX_TEXT_FILE_BYTES {
        return Err(BridgeError::new(
            "latex_file_too_large",
            "文本文件超过 5 MB 限制",
        ));
    }
    fs::read_to_string(&absolute)
        .map_err(|error| BridgeError::new("latex_file_error", format!("无法读取文件：{error}")))
}

#[tauri::command]
pub fn read_latex_asset(
    manager: State<'_, Arc<LatexManager>>,
    project_id: String,
    path: String,
) -> Result<Vec<u8>, BridgeError> {
    let project_dir = manager.project_dir(&project_id)?;
    let relative = validate_user_relative_path(&path)?;
    let extension = relative
        .extension()
        .and_then(|value| value.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    if !ASSET_EXTENSIONS.contains(&extension.as_str()) {
        return Err(BridgeError::new(
            "latex_asset_unsupported",
            "该文件不是可预览的 LaTeX 资源",
        ));
    }
    let absolute = safe_existing_path(&project_dir, &relative)?;
    let metadata = fs::metadata(&absolute).map_err(|error| {
        BridgeError::new("latex_asset_error", format!("无法读取资源信息：{error}"))
    })?;
    if metadata.len() > MAX_ASSET_BYTES {
        return Err(BridgeError::new(
            "latex_asset_too_large",
            "资源文件超过 100 MB 限制",
        ));
    }
    fs::read(&absolute)
        .map_err(|error| BridgeError::new("latex_asset_error", format!("无法读取资源：{error}")))
}

#[tauri::command]
pub fn read_latex_preview(
    manager: State<'_, Arc<LatexManager>>,
    project_id: String,
) -> Result<Vec<u8>, BridgeError> {
    let project_dir = manager.metadata_dir(&project_id)?;
    let preview = project_dir.join(".build").join(PREVIEW_PDF_NAME);
    if !preview.is_file() {
        return Err(BridgeError::new(
            "latex_preview_not_found",
            "还没有可用的编译预览",
        ));
    }
    let metadata = fs::metadata(&preview).map_err(|error| {
        BridgeError::new("latex_preview_error", format!("无法读取预览文件：{error}"))
    })?;
    if metadata.len() > MAX_ASSET_BYTES {
        return Err(BridgeError::new(
            "latex_preview_too_large",
            "编译后的 PDF 超过 100 MB 限制",
        ));
    }
    fs::read(&preview).map_err(|error| {
        BridgeError::new(
            "latex_preview_error",
            format!("无法读取编译后的 PDF：{error}"),
        )
    })
}

#[tauri::command]
pub fn get_latex_completion_context(
    manager: State<'_, Arc<LatexManager>>,
    project_id: String,
) -> Result<LatexCompletionContext, BridgeError> {
    let project_dir = manager.project_dir(&project_id)?;
    let mut labels = Vec::new();
    let mut citations = Vec::new();
    let mut assets = Vec::new();
    collect_completion_context(
        &project_dir,
        Path::new(""),
        &mut labels,
        &mut citations,
        &mut assets,
    )?;
    sort_and_dedup(&mut labels);
    sort_and_dedup(&mut citations);
    sort_and_dedup(&mut assets);
    labels.truncate(500);
    citations.truncate(1000);
    assets.truncate(500);
    Ok(LatexCompletionContext {
        citations,
        labels,
        assets,
    })
}

#[tauri::command]
pub fn forward_sync_latex(
    manager: State<'_, Arc<LatexManager>>,
    project_id: String,
    path: String,
    line: u32,
) -> Result<LatexForwardSync, BridgeError> {
    let project_dir = manager.project_dir(&project_id)?;
    let relative = validate_user_relative_path(&path)?;
    safe_existing_path(&project_dir, &relative)?;
    let content = read_synctex_content(&manager.metadata_dir(&project_id)?)?;
    parse_forward_sync(&content, &wire_path(&relative), line.max(1)).ok_or_else(|| {
        BridgeError::new(
            "synctex_no_match",
            "没有找到该行对应的 PDF 位置，请尝试文件正文行",
        )
    })
}

#[tauri::command]
pub fn reverse_sync_latex(
    manager: State<'_, Arc<LatexManager>>,
    project_id: String,
    page: u32,
    x: f64,
    y: f64,
) -> Result<LatexReverseSync, BridgeError> {
    if !x.is_finite() || !y.is_finite() || page == 0 {
        return Err(BridgeError::new(
            "synctex_invalid_position",
            "PDF 定位坐标无效",
        ));
    }
    let project_dir = manager.project_dir(&project_id)?;
    let content = read_synctex_content(&manager.metadata_dir(&project_id)?)?;
    let parsed = parse_reverse_sync(&content, page, x.max(0.0), y.max(0.0))
        .ok_or_else(|| BridgeError::new("synctex_no_match", "没有找到该 PDF 位置对应的源码"))?;
    let path = resolve_sync_source_path(&project_dir, &parsed.input_path)?;
    Ok(LatexReverseSync {
        path,
        line: parsed.line,
        x: parsed.x,
        y: parsed.y,
    })
}

#[tauri::command]
pub async fn propose_latex_edit(
    bridge: State<'_, Arc<AgentRouter>>,
    manager: State<'_, Arc<LatexManager>>,
    request: LatexEditRequest,
) -> Result<LatexEditProposal, BridgeError> {
    let project_dir = manager.project_dir(&request.project_id)?;
    let relative = validate_user_relative_path(&request.path)?;
    if relative
        .extension()
        .and_then(|value| value.to_str())
        .is_none_or(|extension| !extension.eq_ignore_ascii_case("tex"))
    {
        return Err(BridgeError::new(
            "latex_edit_unsupported",
            "仅支持修改 .tex 源码文件",
        ));
    }
    let absolute = safe_existing_path(&project_dir, &relative)?;
    let source = fs::read_to_string(&absolute).map_err(|error| {
        BridgeError::new(
            "latex_edit_read_failed",
            format!("无法读取源码文件：{error}"),
        )
    })?;
    let normalized_source = source.replace("\r\n", "\n");
    let lines: Vec<&str> = normalized_source.split('\n').collect();
    if lines.is_empty() {
        return Err(BridgeError::new(
            "latex_edit_empty",
            "源码文件为空，无法生成修改",
        ));
    }
    let start_line = request.start_line.clamp(1, lines.len() as u32);
    let end_line = request.end_line.clamp(start_line, lines.len() as u32);
    let original = lines[(start_line - 1) as usize..end_line as usize].join("\n");
    if original.trim().is_empty() {
        return Err(BridgeError::new(
            "latex_edit_empty_region",
            "选中的 PDF 内容没有映射到可修改的源码行",
        ));
    }
    let prompt = build_latex_edit_prompt(
        &wire_path(&relative),
        start_line,
        end_line,
        &original,
        request.selected_text.trim(),
        request.instruction.trim(),
    );
    let project_path = path_to_string(&project_dir)?;
    let workspace_id = format!(
        "latex-edit-{}",
        &request.project_id[..request.project_id.len().min(40)]
    );
    let outcome = bridge
        .inner()
        .run_turn(RunTurnRequest {
            control: None,
            thread_id: None,
            workspace_id: Some(workspace_id),
            project_path: Some(project_path),
            prompt,
            local_images: Vec::new(),
            output_schema: None,
            paper_context: None,
            context_file: None,
            developer_instructions: None,
            permission_mode: request.permission_mode,
        })
        .await?;
    let replacement = extract_assistant_text(&outcome)
        .map(|value| clean_latex_edit_replacement(&value))
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| {
            let detail = outcome
                .completed
                .pointer("/turn/error/message")
                .and_then(Value::as_str)
                .filter(|message| !message.trim().is_empty())
                .unwrap_or("Agent 没有返回可应用的修改内容");
            BridgeError::new("latex_edit_empty", detail)
        })?;
    Ok(LatexEditProposal {
        path: wire_path(&relative),
        start_line,
        end_line,
        original,
        replacement,
    })
}

#[tauri::command]
pub async fn propose_latex_compile_fix(
    bridge: State<'_, Arc<AgentRouter>>,
    manager: State<'_, Arc<LatexManager>>,
    request: LatexCompileFixRequest,
) -> Result<LatexCompileFixProposal, BridgeError> {
    let project_dir = manager.project_dir(&request.project_id)?;
    let main_relative = validate_user_relative_path(&request.main_file)?;
    ensure_text_extension(&main_relative)?;
    let sources = collect_compile_fix_sources(
        &project_dir,
        &wire_path(&main_relative),
        &request.diagnostics,
    )?;
    let prompt = build_compile_fix_prompt(
        &wire_path(&main_relative),
        &request.diagnostics,
        &request.log,
        &sources,
    );
    let project_path = path_to_string(&project_dir)?;
    let workspace_id = format!(
        "latex-compile-fix-{}",
        &request.project_id[..request.project_id.len().min(32)]
    );
    let outcome = bridge
        .inner()
        .run_turn(RunTurnRequest {
            control: None,
            thread_id: None,
            workspace_id: Some(workspace_id),
            project_path: Some(project_path),
            prompt,
            local_images: Vec::new(),
            output_schema: Some(json!({
                "type": "object",
                "properties": {
                    "summary": {"type": "string"},
                    "edits": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": {
                                "path": {"type": "string"},
                                "startLine": {"type": "integer"},
                                "endLine": {"type": "integer"},
                                "replacement": {"type": "string"}
                            },
                            "required": ["path", "startLine", "endLine", "replacement"],
                            "additionalProperties": false
                        }
                    }
                },
                "required": ["summary", "edits"],
                "additionalProperties": false
            })),
            paper_context: None,
            context_file: None,
            developer_instructions: None,
            permission_mode: request.permission_mode,
        })
        .await?;
    let response = extract_assistant_text(&outcome)
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| {
            let detail = outcome
                .completed
                .pointer("/turn/error/message")
                .and_then(Value::as_str)
                .filter(|message| !message.trim().is_empty())
                .unwrap_or("Agent 没有返回编译修复方案");
            BridgeError::new("latex_compile_fix_empty", detail)
        })?;
    parse_compile_fix_response(&project_dir, &response)
}

#[tauri::command]
pub fn apply_latex_compile_fix(
    manager: State<'_, Arc<LatexManager>>,
    project_id: String,
    edits: Vec<LatexEditProposal>,
) -> Result<(), BridgeError> {
    apply_compile_fix_edits(manager.inner(), &project_id, edits)
}

#[tauri::command]
pub async fn run_latex_chat(
    bridge: State<'_, Arc<AgentRouter>>,
    manager: State<'_, Arc<LatexManager>>,
    request: LatexChatRequest,
) -> Result<LatexChatResponse, BridgeError> {
    let message = request.message.trim();
    if message.is_empty() {
        return Err(BridgeError::new("latex_chat_empty", "对话内容不能为空"));
    }
    let project_dir = manager.project_dir(&request.project_id)?;
    let project_path = path_to_string(&project_dir)?;
    let workspace_id = format!(
        "latex-chat-{}",
        &request.project_id[..request.project_id.len().min(44)]
    );
    let make_request = |thread_id: Option<String>| {
        let developer_instructions = thread_id
            .is_none()
            .then(|| build_latex_chat_developer_instructions(&project_dir))
            .flatten();
        RunTurnRequest {
            control: None,
            thread_id,
            workspace_id: Some(workspace_id.clone()),
            project_path: Some(project_path.clone()),
            prompt: message.to_owned(),
            local_images: Vec::new(),
            output_schema: None,
            paper_context: None,
            context_file: None,
            developer_instructions,
            permission_mode: request.permission_mode,
        }
    };
    let outcome = match bridge
        .inner()
        .run_turn(make_request(request.thread_id.clone()))
        .await
    {
        Ok(outcome) => outcome,
        Err(error) if error.code == "thread_not_found" && request.thread_id.is_some() => {
            bridge.inner().run_turn(make_request(None)).await?
        }
        Err(error) => return Err(error),
    };
    let answer = extract_latex_chat_answer(&outcome)?;
    Ok(LatexChatResponse {
        thread_id: outcome.thread_id,
        status: outcome.status,
        answer,
    })
}

fn extract_latex_chat_answer(outcome: &crate::agent::TurnOutcome) -> Result<String, BridgeError> {
    let thread_reset = outcome
        .completed
        .get("threadReset")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if outcome.status == "failed" {
        let raw_detail = crate::agent::codex::turn_error_message(outcome)
            .unwrap_or_else(|| "Agent 未能完成本轮任务".to_owned());
        let friendly = crate::agent::codex::format_friendly_turn_error(&raw_detail, thread_reset);
        let code = if thread_reset {
            "latex_chat_thread_reset"
        } else {
            "latex_chat_failed"
        };
        return Err(BridgeError::new(code, friendly));
    }
    extract_assistant_text(outcome)
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| {
            let raw_detail = crate::agent::codex::turn_error_message(outcome)
                .unwrap_or_else(|| "Agent 没有返回可显示的对话内容".to_owned());
            let friendly =
                crate::agent::codex::format_friendly_turn_error(&raw_detail, thread_reset);
            BridgeError::new("latex_chat_empty", friendly)
        })
}

fn build_latex_chat_developer_instructions(project_dir: &Path) -> Option<String> {
    let large_images = scan_large_latex_images(project_dir, LARGE_LATEX_IMAGE_BYTES);
    if large_images.is_empty() {
        return None;
    }
    let mut lines = String::from(
        "本项目包含以下体积超过 10 MB 的图片文件（即使像素尺寸不大，也可能因元数据或编码方式导致体积过大）：\n",
    );
    for (relative_path, bytes) in &large_images {
        let megabytes = *bytes as f64 / (1024.0 * 1024.0);
        lines.push_str(&format!("- {relative_path}（{megabytes:.1} MB）\n"));
    }
    lines.push_str(
        "查看项目图片时请遵守以下约定：\n\
1. 切勿直接对上述大图片原路径调用 view_image，否则容易超过模型接口的单图大小上限（20–32 MB）导致请求失败。\n\
2. 如需核对其中某张图的内容，请先将其在 .build/ 或系统临时目录中重新编码/压缩为不超过 2 MB 的临时预览图，再对临时预览图调用 view_image；绝对不要修改或覆盖项目原始图片文件。\n\
3. 如果仅通过 .tex 源码和图注即可完成修改，无需查看原图。",
    );
    Some(lines)
}

fn scan_large_latex_images(project_dir: &Path, threshold_bytes: u64) -> Vec<(String, u64)> {
    let mut found = Vec::new();
    let mut visited = 0usize;
    let mut stack = vec![(project_dir.to_path_buf(), PathBuf::new())];
    while let Some((current_dir, relative_dir)) = stack.pop() {
        let Ok(entries) = fs::read_dir(&current_dir) else {
            continue;
        };
        for entry in entries.flatten() {
            visited += 1;
            if visited > MAX_SCANNED_IMAGE_ENTRIES {
                break;
            }
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            if file_type.is_symlink() {
                continue;
            }
            let name = entry.file_name();
            let Some(name_str) = name.to_str() else {
                continue;
            };
            if name_str.starts_with('.') {
                continue;
            }
            let relative = if relative_dir.as_os_str().is_empty() {
                PathBuf::from(name_str)
            } else {
                relative_dir.join(name_str)
            };
            let path = entry.path();
            if file_type.is_dir() {
                stack.push((path, relative));
                continue;
            }
            if !file_type.is_file() {
                continue;
            }
            let is_raster = relative
                .extension()
                .and_then(|value| value.to_str())
                .map(str::to_ascii_lowercase)
                .is_some_and(|ext| RASTER_IMAGE_EXTENSIONS.contains(&ext.as_str()));
            if !is_raster {
                continue;
            }
            if let Ok(metadata) = entry.metadata()
                && metadata.len() >= threshold_bytes
            {
                found.push((wire_path(&relative), metadata.len()));
            }
        }
        if visited > MAX_SCANNED_IMAGE_ENTRIES {
            break;
        }
    }
    found.sort_by(|left, right| right.1.cmp(&left.1).then_with(|| left.0.cmp(&right.0)));
    found.truncate(MAX_REPORTED_LARGE_IMAGES);
    found
}

#[tauri::command]
pub fn export_latex_project(
    manager: State<'_, Arc<LatexManager>>,
    project_id: String,
    destination_path: String,
) -> Result<String, BridgeError> {
    export_project_to_path(manager.inner(), &project_id, &destination_path)
}

fn export_project_to_path(
    manager: &LatexManager,
    project_id: &str,
    destination_path: &str,
) -> Result<String, BridgeError> {
    let mut project = manager.load_meta(project_id)?;
    let project_dir = manager.project_dir_for_meta(&project)?;
    let _guard = manager
        .registration
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let main = validate_user_relative_path(&project.main_file)?;
    if !safe_existing_path(&project_dir, &main)?.is_file()
        || main.components().any(|c| {
            c.as_os_str().to_string_lossy().starts_with('.')
                || matches!(
                    c.as_os_str().to_str(),
                    Some("target" | "node_modules" | "__pycache__")
                )
        })
    {
        return Err(BridgeError::new(
            "latex_export_error",
            "请确认论文主文件可导出",
        ));
    }
    project.root_path = None;
    let packaged_meta = serde_json::to_vec_pretty(&project)
        .map_err(|error| BridgeError::new("latex_meta_error", error.to_string()))?;
    validate_project_name(&project.name)?;
    let destination = validate_zip_destination(destination_path)?;
    if let Some(parent) = destination.parent() {
        fs::create_dir_all(parent).map_err(|error| {
            BridgeError::new("latex_export_error", format!("无法创建导出目录：{error}"))
        })?;
    }
    let parent = destination
        .parent()
        .unwrap()
        .canonicalize()
        .map_err(|e| BridgeError::new("latex_export_error", e.to_string()))?;
    if parent.starts_with(&project_dir) {
        return Err(BridgeError::new(
            "latex_export_error",
            "请把压缩包保存到工程目录之外",
        ));
    }
    safety::replace(&destination, |file| {
        let mut writer = ZipWriter::new(file);
        let options = SimpleFileOptions::default()
            .compression_method(CompressionMethod::Deflated)
            .unix_permissions(0o644);
        let mut exported = 0usize;
        let mut total_bytes = 0u64;
        export_directory(
            &mut writer,
            options,
            &project_dir,
            Path::new(""),
            &mut exported,
            &mut total_bytes,
        )?;
        writer
            .start_file("project.json", options)
            .map_err(|error| BridgeError::new("latex_export_error", error.to_string()))?;
        writer
            .write_all(&packaged_meta)
            .map_err(|error| BridgeError::new("latex_export_error", error.to_string()))?;
        writer.finish().map_err(|error| {
            BridgeError::new("latex_export_error", format!("无法完成项目导出：{error}"))
        })?;
        path_to_string(&destination)
    })
}

#[tauri::command]
pub fn import_latex_project(
    manager: State<'_, Arc<LatexManager>>,
    source_path: String,
    name: Option<String>,
) -> Result<LatexProjectSummary, BridgeError> {
    import_project_from_archive(manager.inner(), &source_path, name)
}

fn import_project_from_archive(
    manager: &LatexManager,
    source_path: &str,
    name: Option<String>,
) -> Result<LatexProjectSummary, BridgeError> {
    let source = fs::canonicalize(Path::new(source_path.trim())).map_err(|error| {
        BridgeError::new("latex_import_error", format!("无法打开项目压缩包：{error}"))
    })?;
    if !source.is_file() || !has_extension(&source, "zip") {
        return Err(BridgeError::new(
            "invalid_latex_archive",
            "请选择 .zip 格式的 SciBento LaTeX 项目",
        ));
    }
    let file = File::open(&source).map_err(|error| {
        BridgeError::new("latex_import_error", format!("无法读取项目压缩包：{error}"))
    })?;
    let mut archive = ZipArchive::new(file).map_err(|error| {
        BridgeError::new("invalid_latex_archive", format!("压缩包格式无效：{error}"))
    })?;
    if archive.len() > MAX_ARCHIVE_ENTRIES {
        return Err(BridgeError::new(
            "latex_archive_too_large",
            "项目压缩包包含过多文件",
        ));
    }

    let packaged_meta = {
        match archive.by_name("project.json") {
            Ok(mut entry) if entry.size() <= 64 * 1024 => {
                let mut bytes = Vec::new();
                entry.read_to_end(&mut bytes).ok();
                serde_json::from_slice::<StoredProject>(&bytes).ok()
            }
            _ => None,
        }
    };
    let template = packaged_meta
        .as_ref()
        .map(|meta| meta.template.as_str())
        .filter(|template| matches!(*template, "zh_article" | "en_article" | "thesis"))
        .unwrap_or("zh_article")
        .to_owned();
    let fallback_name = source
        .file_stem()
        .and_then(|value| value.to_str())
        .unwrap_or("导入的论文")
        .trim_end_matches(".texproj");
    let project_name = match name {
        Some(value) if !value.trim().is_empty() => value,
        _ => packaged_meta
            .as_ref()
            .map(|meta| meta.name.clone())
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(|| fallback_name.to_owned()),
    };
    let project_name = validate_project_name(&project_name)?;
    let project_id = Uuid::new_v4().simple().to_string();
    let project_dir = manager.metadata_dir(&project_id)?;
    fs::create_dir_all(&project_dir).map_err(|error| {
        BridgeError::new(
            "latex_import_error",
            format!("无法创建导入项目目录：{error}"),
        )
    })?;
    let mut extracted_bytes = 0u64;
    for index in 0..archive.len() {
        let mut entry = match archive.by_index(index) {
            Ok(entry) => entry,
            Err(error) => {
                let _ = fs::remove_dir_all(&project_dir);
                return Err(BridgeError::new(
                    "invalid_latex_archive",
                    format!("无法读取压缩包条目：{error}"),
                ));
            }
        };
        if entry.is_dir() {
            continue;
        }
        let raw_name = entry.name().replace('\\', "/");
        if raw_name == "project.json" {
            continue;
        }
        let relative = match validate_user_relative_path(&raw_name) {
            Ok(relative) => relative,
            Err(error) => {
                let _ = fs::remove_dir_all(&project_dir);
                return Err(error);
            }
        };
        if !is_importable_extension(&relative) {
            let _ = fs::remove_dir_all(&project_dir);
            return Err(BridgeError::new(
                "invalid_latex_archive",
                format!("压缩包包含不支持的文件：{}", wire_path(&relative)),
            ));
        }
        if entry.size() > MAX_ASSET_BYTES
            || extracted_bytes.saturating_add(entry.size()) > MAX_ARCHIVE_BYTES
        {
            let _ = fs::remove_dir_all(&project_dir);
            return Err(BridgeError::new(
                "latex_archive_too_large",
                "项目解压后超过 200 MB 限制",
            ));
        }
        let destination = match prepare_archive_destination(&project_dir, &relative) {
            Ok(destination) => destination,
            Err(error) => {
                let _ = fs::remove_dir_all(&project_dir);
                return Err(error);
            }
        };
        let mut output = match File::create(&destination) {
            Ok(output) => output,
            Err(error) => {
                let _ = fs::remove_dir_all(&project_dir);
                return Err(BridgeError::new(
                    "latex_import_error",
                    format!("无法写入 {}：{error}", wire_path(&relative)),
                ));
            }
        };
        if let Err(error) = io::copy(&mut entry, &mut output) {
            let _ = fs::remove_dir_all(&project_dir);
            return Err(BridgeError::new(
                "latex_import_error",
                format!("无法解压 {}：{error}", wire_path(&relative)),
            ));
        }
        extracted_bytes = extracted_bytes.saturating_add(entry.size());
    }

    let main_file = packaged_meta
        .as_ref()
        .map(|meta| meta.main_file.clone())
        .filter(|path| validate_user_relative_path(path).is_ok())
        .filter(|path| project_dir.join(path).is_file())
        .unwrap_or_else(|| {
            if project_dir.join("main.tex").is_file() {
                "main.tex".to_owned()
            } else {
                first_tex_file(&project_dir).unwrap_or_default()
            }
        });
    if main_file.is_empty() || !project_dir.join(&main_file).is_file() {
        let _ = fs::remove_dir_all(&project_dir);
        return Err(BridgeError::new(
            "invalid_latex_archive",
            "项目压缩包中没有找到可用的 .tex 主文件",
        ));
    }
    let mut project = StoredProject {
        id: project_id,
        name: project_name,
        template,
        main_file,
        updated_at: now_millis(),
        root_path: None,
    };
    manager.save_meta(&mut project)?;
    manager.summary(project)
}

#[tauri::command]
pub fn write_latex_file(
    manager: State<'_, Arc<LatexManager>>,
    project_id: String,
    path: String,
    content: String,
    expected_content: Option<String>,
) -> Result<(), BridgeError> {
    if content.len() as u64 > MAX_TEXT_FILE_BYTES {
        return Err(BridgeError::new(
            "latex_file_too_large",
            "文本文件超过 5 MB 限制",
        ));
    }
    let project_dir = manager.project_dir(&project_id)?;
    let relative = validate_user_relative_path(&path)?;
    ensure_text_extension(&relative)?;
    let absolute = safe_new_path(&project_dir, &relative)?;
    let _guard = manager
        .registration
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if let Some(expected) = expected_content
        && fs::read_to_string(&absolute).ok().as_ref() != Some(&expected)
    {
        return Err(BridgeError::new(
            "latex_source_changed",
            "文件已被其他页面或外部程序修改。请先复制当前修改，再重新载入文件。",
        ));
    }
    write_file(&absolute, content.as_bytes())?;
    touch_project(&manager, &project_id)?;
    Ok(())
}

#[tauri::command]
pub fn create_latex_entry(
    manager: State<'_, Arc<LatexManager>>,
    project_id: String,
    path: String,
    kind: String,
) -> Result<(), BridgeError> {
    let project_dir = manager.project_dir(&project_id)?;
    let relative = validate_user_relative_path(&path)?;
    let absolute = safe_new_path(&project_dir, &relative)?;
    if absolute.exists() {
        return Err(BridgeError::new(
            "latex_path_exists",
            "同名文件或文件夹已经存在",
        ));
    }
    match kind.as_str() {
        "folder" => {
            if relative.extension().is_some() {
                return Err(BridgeError::new(
                    "invalid_latex_path",
                    "文件夹名称不应包含扩展名",
                ));
            }
            fs::create_dir(&absolute).map_err(|error| {
                BridgeError::new("latex_filesystem_error", format!("无法创建文件夹：{error}"))
            })?;
        }
        "file" => {
            ensure_text_extension(&relative)?;
            let initial = initial_content_for(&relative);
            fs::write(&absolute, initial).map_err(|error| {
                BridgeError::new("latex_filesystem_error", format!("无法创建文件：{error}"))
            })?;
        }
        _ => {
            return Err(BridgeError::new(
                "invalid_latex_entry",
                "仅支持创建文件或文件夹",
            ));
        }
    }
    touch_project(&manager, &project_id)?;
    Ok(())
}

#[tauri::command]
pub fn check_latex_path_available(
    manager: State<'_, Arc<LatexManager>>,
    project_id: String,
    path: String,
    ignore_path: Option<String>,
) -> Result<bool, BridgeError> {
    let project_dir = manager.project_dir(&project_id)?;
    let relative = validate_user_relative_path(&path)?;
    let absolute = safe_new_path(&project_dir, &relative)?;
    if !absolute.exists() {
        return Ok(true);
    }
    let ignored = ignore_path
        .as_deref()
        .map(validate_user_relative_path)
        .transpose()?
        .map(|value| wire_path(&value));
    Ok(ignored.as_deref() == Some(wire_path(&relative).as_str()))
}

#[tauri::command]
pub fn rename_latex_entry(
    manager: State<'_, Arc<LatexManager>>,
    project_id: String,
    old_path: String,
    new_path: String,
) -> Result<(), BridgeError> {
    let project_dir = manager.project_dir(&project_id)?;
    let old_relative = validate_user_relative_path(&old_path)?;
    let new_relative = validate_user_relative_path(&new_path)?;
    let old_absolute = safe_existing_path(&project_dir, &old_relative)?;
    let new_absolute = safe_new_path(&project_dir, &new_relative)?;
    manager.protect_other_entries(&project_id, &old_absolute)?;
    let old_is_directory = old_absolute.is_dir();
    let old_is_file = old_absolute.is_file();
    if new_absolute.exists() {
        return Err(BridgeError::new(
            "latex_path_exists",
            "目标文件或文件夹已经存在",
        ));
    }
    let mut meta = manager.load_meta(&project_id)?;
    let old_wire = wire_path(&old_relative);
    let new_wire = wire_path(&new_relative);
    if old_wire == new_wire {
        return Ok(());
    }
    if old_is_directory && path_contains(&meta.main_file, &old_wire) {
        return Err(BridgeError::new(
            "latex_main_file_protected",
            "不能重命名包含主文件的文件夹",
        ));
    }
    if old_wire == meta.main_file
        && (!old_is_file
            || new_relative
                .extension()
                .and_then(|value| value.to_str())
                .is_none_or(|extension| !extension.eq_ignore_ascii_case("tex")))
    {
        return Err(BridgeError::new(
            "invalid_latex_path",
            "主文件必须保持 .tex 扩展名",
        ));
    }
    fs::rename(&old_absolute, &new_absolute).map_err(|error| {
        BridgeError::new("latex_filesystem_error", format!("无法重命名：{error}"))
    })?;
    if old_wire == meta.main_file {
        meta.main_file = new_wire.clone();
    }
    rewrite_project_references(
        &project_dir,
        &[ReferenceRewrite {
            old_path: old_wire,
            new_path: new_wire,
            is_directory: old_is_directory,
        }],
    )?;
    manager.save_meta(&mut meta)?;
    Ok(())
}

#[tauri::command]
pub fn delete_latex_entry(
    manager: State<'_, Arc<LatexManager>>,
    project_id: String,
    path: String,
) -> Result<(), BridgeError> {
    delete_entries_internal(&manager, &project_id, vec![path])?;
    Ok(())
}

#[tauri::command]
pub fn delete_latex_entries(
    manager: State<'_, Arc<LatexManager>>,
    project_id: String,
    paths: Vec<String>,
) -> Result<LatexEntryMutation, BridgeError> {
    delete_entries_internal(&manager, &project_id, paths)
}

#[tauri::command]
pub fn move_latex_entries(
    manager: State<'_, Arc<LatexManager>>,
    project_id: String,
    paths: Vec<String>,
    target_directory: String,
) -> Result<LatexEntryMutation, BridgeError> {
    move_entries_internal(&manager, &project_id, paths, &target_directory)
}

#[tauri::command]
pub fn copy_latex_entries(
    manager: State<'_, Arc<LatexManager>>,
    project_id: String,
    paths: Vec<String>,
    target_directory: String,
) -> Result<LatexEntryMutation, BridgeError> {
    copy_entries_internal(&manager, &project_id, paths, &target_directory)
}

#[tauri::command]
pub fn import_latex_asset(
    manager: State<'_, Arc<LatexManager>>,
    project_id: String,
    directory: String,
    source_path: String,
) -> Result<String, BridgeError> {
    import_asset_source(manager.inner(), &project_id, &directory, &source_path)
}

fn import_asset_source(
    manager: &LatexManager,
    project_id: &str,
    directory: &str,
    source_path: &str,
) -> Result<String, BridgeError> {
    let project_dir = manager.project_dir(project_id)?;
    let source = fs::canonicalize(Path::new(source_path.trim())).map_err(|error| {
        BridgeError::new("latex_asset_error", format!("无法读取源文件：{error}"))
    })?;
    if !source.is_file() {
        return Err(BridgeError::new("latex_asset_error", "导入源路径不是文件"));
    }
    let metadata = fs::metadata(&source)
        .map_err(|error| BridgeError::new("latex_asset_error", error.to_string()))?;
    if metadata.len() > MAX_ASSET_BYTES {
        return Err(BridgeError::new(
            "latex_asset_too_large",
            "资源文件超过 100 MB 限制",
        ));
    }
    let extension = source
        .extension()
        .and_then(|value| value.to_str())
        .map(str::to_ascii_lowercase)
        .ok_or_else(|| BridgeError::new("latex_asset_error", "资源文件缺少扩展名"))?;
    if !ASSET_EXTENSIONS.contains(&extension.as_str()) {
        return Err(BridgeError::new(
            "latex_asset_unsupported",
            "仅支持导入 PNG、JPG、PDF 或 EPS 资源",
        ));
    }
    if !asset_file_signature_matches(&source, &extension)? {
        return Err(BridgeError::new(
            "latex_asset_invalid",
            "文件内容与图片扩展名不匹配",
        ));
    }
    let content_hash = sha256_file(&source)
        .map_err(|error| BridgeError::new("latex_asset_error", error.to_string()))?;
    if let Some(existing) = find_duplicate_asset(&project_dir, metadata.len(), &content_hash)? {
        return Ok(existing);
    }
    let absolute_dir = prepare_asset_directory(&project_dir, directory)?;
    let file_name = source
        .file_stem()
        .and_then(|value| value.to_str())
        .ok_or_else(|| BridgeError::new("latex_asset_error", "资源文件名无效"))?;
    let destination = unique_asset_destination(&absolute_dir, file_name, &extension);
    fs::copy(&source, &destination).map_err(|error| {
        BridgeError::new(
            "latex_filesystem_error",
            format!("无法复制资源文件：{error}"),
        )
    })?;
    touch_project(manager, project_id)?;
    relative_project_path(&project_dir, &destination)
}

#[tauri::command]
pub fn save_latex_asset_bytes(
    manager: State<'_, Arc<LatexManager>>,
    project_id: String,
    directory: String,
    file_name: String,
    bytes: Vec<u8>,
) -> Result<String, BridgeError> {
    save_asset_bytes_internal(manager.inner(), &project_id, &directory, &file_name, &bytes)
}

#[tauri::command]
pub fn save_latex_project_file_bytes(
    manager: State<'_, Arc<LatexManager>>,
    project_id: String,
    directory: String,
    file_name: String,
    bytes: Vec<u8>,
) -> Result<String, BridgeError> {
    save_project_file_bytes_internal(manager.inner(), &project_id, &directory, &file_name, &bytes)
}

#[tauri::command]
pub fn get_latex_asset_usage(
    manager: State<'_, Arc<LatexManager>>,
    project_id: String,
    path: String,
) -> Result<usize, BridgeError> {
    let project_dir = manager.project_dir(&project_id)?;
    let relative = validate_user_relative_path(&path)?;
    let extension = relative
        .extension()
        .and_then(|value| value.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    if !ASSET_EXTENSIONS.contains(&extension.as_str()) {
        return Err(BridgeError::new(
            "latex_asset_unsupported",
            "该文件不是 LaTeX 图片资源",
        ));
    }
    let removed = [RemovedReference {
        path: wire_path(&relative),
        is_directory: false,
    }];
    let mut files = Vec::new();
    collect_reference_files(&project_dir, Path::new(""), &mut files)?;
    let mut usage = 0usize;
    for file in files {
        let Ok(content) = fs::read_to_string(file) else {
            continue;
        };
        transform_latex_path_commands(&content, |command, argument| {
            if command == "includegraphics" && argument_matches_removed(argument, &removed) {
                usage += 1;
            }
            ArgumentEdit::Keep
        });
    }
    Ok(usage)
}

fn save_asset_bytes_internal(
    manager: &LatexManager,
    project_id: &str,
    directory: &str,
    file_name: &str,
    bytes: &[u8],
) -> Result<String, BridgeError> {
    if bytes.is_empty() {
        return Err(BridgeError::new("latex_asset_empty", "剪贴板图片内容为空"));
    }
    if bytes.len() > MAX_INLINE_ASSET_BYTES {
        return Err(BridgeError::new(
            "latex_asset_too_large",
            "粘贴或拖入的文件超过 50 MB 限制，请使用“插入图片”按钮",
        ));
    }
    let project_dir = manager.project_dir(project_id)?;
    let raw_name = Path::new(file_name.trim())
        .file_name()
        .and_then(|value| value.to_str())
        .ok_or_else(|| BridgeError::new("latex_asset_error", "图片文件名无效"))?;
    let extension = Path::new(raw_name)
        .extension()
        .and_then(|value| value.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    if !matches!(extension.as_str(), "png" | "jpg" | "jpeg" | "pdf" | "eps") {
        return Err(BridgeError::new(
            "latex_asset_unsupported",
            "直接粘贴或拖入仅支持 PNG、JPG、PDF 或 EPS",
        ));
    }
    if !asset_signature_matches(&extension, bytes) {
        return Err(BridgeError::new(
            "latex_asset_invalid",
            "剪贴板图片内容与文件格式不匹配",
        ));
    }
    let stem = Path::new(raw_name)
        .file_stem()
        .and_then(|value| value.to_str())
        .unwrap_or("pasted-image");
    let safe_stem = safe_asset_stem(stem);
    let content_hash = sha256_bytes(bytes);
    if let Some(existing) = find_duplicate_asset(&project_dir, bytes.len() as u64, &content_hash)? {
        return Ok(existing);
    }
    let absolute_dir = prepare_asset_directory(&project_dir, directory)?;
    let destination = unique_asset_destination(&absolute_dir, &safe_stem, &extension);
    fs::write(&destination, bytes).map_err(|error| {
        BridgeError::new(
            "latex_filesystem_error",
            format!("无法保存剪贴板图片：{error}"),
        )
    })?;
    touch_project(manager, project_id)?;
    relative_project_path(&project_dir, &destination)
}

fn save_project_file_bytes_internal(
    manager: &LatexManager,
    project_id: &str,
    directory: &str,
    file_name: &str,
    bytes: &[u8],
) -> Result<String, BridgeError> {
    if bytes.is_empty() {
        return Err(BridgeError::new("latex_file_empty", "拖入的文件内容为空"));
    }
    if bytes.len() > MAX_INLINE_ASSET_BYTES {
        return Err(BridgeError::new(
            "latex_file_too_large",
            "拖入的文件超过 50 MB 限制",
        ));
    }
    let project_dir = manager.project_dir(project_id)?;
    let absolute_dir = if directory.trim().is_empty() {
        fs::canonicalize(&project_dir)
            .map_err(|error| BridgeError::new("latex_filesystem_error", error.to_string()))?
    } else {
        prepare_asset_directory(&project_dir, directory)?
    };
    let safe_name = safe_project_file_name(file_name)?;
    if directory.trim().is_empty() && safe_name.eq_ignore_ascii_case("project.json") {
        return Err(BridgeError::new(
            "invalid_latex_path",
            "project.json 是项目保留元数据文件",
        ));
    }
    let destination = unique_project_destination(&absolute_dir, &safe_name);
    fs::write(&destination, bytes).map_err(|error| {
        BridgeError::new(
            "latex_filesystem_error",
            format!("无法保存拖入的文件：{error}"),
        )
    })?;
    touch_project(manager, project_id)?;
    relative_project_path(&project_dir, &destination)
}

#[tauri::command]
pub async fn compile_latex_project(
    app: AppHandle,
    manager: State<'_, Arc<LatexManager>>,
    request: LatexCompileRequest,
) -> Result<LatexBuildResult, BridgeError> {
    let manager = manager.inner().clone();
    let id = request.project_id.trim().to_owned();
    if !manager
        .building
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(id.clone())
    {
        return Err(BridgeError::new(
            "latex_build_in_progress",
            "该论文正在编译",
        ));
    }
    struct BuildGuard(Arc<LatexManager>, String);
    impl Drop for BuildGuard {
        fn drop(&mut self) {
            self.0
                .building
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&self.1);
        }
    }
    let _guard = BuildGuard(manager.clone(), id);
    compile_project_impl(app, manager, request).await
}

#[tauri::command]
pub fn cancel_latex_build(
    manager: State<'_, Arc<LatexManager>>,
    project_id: String,
) -> Result<bool, BridgeError> {
    validate_project_id(&project_id)?;
    let active = manager
        .active
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .remove(&project_id);
    if let Some(build) = active {
        build.cancelled.store(true, Ordering::SeqCst);
        let _ = build.child.kill();
        Ok(true)
    } else {
        Ok(false)
    }
}

async fn compile_project_impl(
    app: AppHandle,
    manager: Arc<LatexManager>,
    request: LatexCompileRequest,
) -> Result<LatexBuildResult, BridgeError> {
    let started = Instant::now();
    let project_id = request.project_id.trim().to_owned();
    validate_project_id(&project_id)?;
    let main_relative = validate_user_relative_path(&request.main_file)?;
    ensure_text_extension(&main_relative)?;
    if main_relative
        .extension()
        .and_then(|value| value.to_str())
        .is_none_or(|extension| !extension.eq_ignore_ascii_case("tex"))
    {
        return Err(BridgeError::new(
            "invalid_latex_path",
            "主文件必须是 .tex 文件",
        ));
    }
    let project_dir = manager.project_dir(&project_id)?;
    let main_absolute = safe_existing_path(&project_dir, &main_relative)?;
    if !main_absolute.is_file() {
        return Err(BridgeError::new("latex_file_error", "找不到 LaTeX 主文件"));
    }

    let build_id = Uuid::new_v4().simple().to_string();
    {
        let active = manager
            .active
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        if active.contains_key(&project_id) {
            return Err(BridgeError::new(
                "latex_build_in_progress",
                "该项目已有编译任务正在运行",
            ));
        }
    }

    let preview_root = manager.metadata_dir(&project_id)?;
    if wire_path(&main_relative) != manager.load_meta(&project_id)?.main_file {
        return Err(BridgeError::new(
            "latex_entry_changed",
            "论文主文件已变更，请重新打开论文",
        ));
    }
    let stamp = preview_root.join(".build/preview.source");
    if stamp.exists() {
        fs::remove_file(&stamp)
            .map_err(|e| BridgeError::new("latex_preview_error", e.to_string()))?;
    }
    let before = safety::fingerprint(&project_dir, &wire_path(&main_relative))?;
    let job_dir = preview_root.join(".build").join("jobs").join(&build_id);
    fs::create_dir_all(&job_dir).map_err(|error| {
        BridgeError::new(
            "latex_filesystem_error",
            format!("无法创建编译目录：{error}"),
        )
    })?;
    let cache_dir = manager.cache_dir.clone();
    fs::create_dir_all(&cache_dir).map_err(|error| {
        BridgeError::new(
            "latex_filesystem_error",
            format!("无法创建 Tectonic 缓存目录：{error}"),
        )
    })?;

    let mut arguments = vec![
        "--untrusted",
        "--keep-logs",
        "--print",
        "--synctex",
        "--color",
        "never",
    ];
    if request.offline {
        arguments.push("--only-cached");
    }
    arguments.push("--outdir");
    let job_dir_string = path_to_string(&job_dir)?;
    arguments.push(&job_dir_string);
    let main_wire = wire_path(&main_relative);
    arguments.push(&main_wire);
    let mut command = app
        .shell()
        .sidecar("tectonic")
        .map_err(|error| {
            BridgeError::new(
                "sidecar_unavailable",
                format!("找不到内置 tectonic sidecar：{error}"),
            )
        })?
        .args(arguments);
    command = command
        .env("TECTONIC_CACHE_DIR", &cache_dir)
        .env("XDG_CACHE_HOME", cache_dir.join("xdg"))
        .current_dir(&project_dir)
        .set_process_group(true)
        .kill_on_drop(true);
    command = apply_network_proxy(command);
    let command = with_sidecar_directory_on_path(command);

    let (mut receiver, child) = command.spawn().map_err(|error| {
        let _ = fs::remove_dir_all(&job_dir);
        BridgeError::new("latex_spawn_failed", format!("无法启动 Tectonic：{error}"))
    })?;
    let cancelled = Arc::new(AtomicBool::new(false));
    manager
        .active
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .insert(
            project_id.clone(),
            ActiveBuild {
                build_id: build_id.clone(),
                child,
                cancelled: cancelled.clone(),
            },
        );

    let mut log = VecDeque::<String>::new();
    let mut exit_code = None;
    let mut stream_error = None;
    let receive = async {
        while let Some(event) = receiver.recv().await {
            match event {
                CommandEvent::Stdout(bytes) | CommandEvent::Stderr(bytes) => {
                    let text = String::from_utf8_lossy(&bytes).trim().to_owned();
                    if text.is_empty() {
                        continue;
                    }
                    if log.len() < MAX_LOG_LINES {
                        log.push_back(text.clone());
                    }
                    let _ = app.emit(
                        EVENT_BUILD_PROGRESS,
                        LatexBuildProgress {
                            project_id: project_id.clone(),
                            line: text,
                        },
                    );
                }
                CommandEvent::Error(message) => {
                    stream_error = Some(message);
                    break;
                }
                CommandEvent::Terminated(payload) => {
                    exit_code = payload.code;
                    break;
                }
                _ => {}
            }
        }
    };

    if timeout(BUILD_TIMEOUT, receive).await.is_err() {
        cancelled.store(true, Ordering::SeqCst);
        stop_active_build(&manager, &project_id, &build_id);
        let _ = fs::remove_dir_all(&job_dir);
        return Err(BridgeError::new(
            "latex_build_timeout",
            "LaTeX 编译超过 15 分钟，已自动终止",
        ));
    }
    finish_active_build(&manager, &project_id, &build_id);
    let was_cancelled = cancelled.load(Ordering::SeqCst);
    let lines: Vec<String> = log.into_iter().collect();
    let main_stem = main_relative
        .file_stem()
        .and_then(|value| value.to_str())
        .unwrap_or("main");
    let duration_ms = started.elapsed().as_millis() as u64;

    if was_cancelled {
        let diagnostics = build_diagnostics(&job_dir, main_stem, &lines);
        let _ = fs::remove_dir_all(&job_dir);
        return Ok(LatexBuildResult {
            success: false,
            cancelled: true,
            exit_code,
            pdf_path: current_preview_path(&preview_root),
            diagnostics,
            log: lines,
            duration_ms,
        });
    }

    if let Some(message) = stream_error {
        let _ = fs::remove_dir_all(&job_dir);
        return Err(BridgeError::new(
            "latex_sidecar_error",
            format!("Tectonic 运行异常：{message}"),
        ));
    }

    if exit_code != Some(0) {
        let diagnostics = build_diagnostics(&job_dir, main_stem, &lines);
        let _ = fs::remove_dir_all(&job_dir);
        return Ok(LatexBuildResult {
            success: false,
            cancelled: false,
            exit_code,
            pdf_path: current_preview_path(&preview_root),
            diagnostics,
            log: lines,
            duration_ms,
        });
    }

    let output_name = format!("{main_stem}.pdf");
    let compiled_pdf = job_dir.join(output_name);
    let preview_pdf = preview_root.join(".build").join(PREVIEW_PDF_NAME);
    if !compiled_pdf.is_file() {
        let _ = fs::remove_dir_all(&job_dir);
        return Err(BridgeError::new(
            "latex_output_missing",
            "Tectonic 已完成，但没有生成 PDF 文件",
        ));
    }
    fs::create_dir_all(preview_pdf.parent().unwrap_or(project_dir.as_path()))
        .map_err(|error| BridgeError::new("latex_filesystem_error", error.to_string()))?;
    safety::copy(&compiled_pdf, &preview_pdf).map_err(|error| {
        let _ = fs::remove_dir_all(&job_dir);
        BridgeError::new(
            "latex_output_copy_failed",
            format!("无法保存编译结果：{error}"),
        )
    })?;
    if before == safety::fingerprint(&project_dir, &wire_path(&main_relative))? {
        safety::atomic(&stamp, before.as_bytes())?;
    }
    let compiled_synctex = job_dir.join(format!("{main_stem}.synctex.gz"));
    let preview_synctex = preview_root.join(".build").join(PREVIEW_SYNCTEX_NAME);
    if compiled_synctex.is_file() {
        if fs::copy(&compiled_synctex, &preview_synctex).is_err() {
            let _ = fs::remove_file(&preview_synctex);
        }
    } else {
        let _ = fs::remove_file(&preview_synctex);
    }
    let diagnostics = build_diagnostics(&job_dir, main_stem, &lines);
    let _ = fs::remove_dir_all(&job_dir);
    touch_project(&manager, &project_id)?;

    Ok(LatexBuildResult {
        success: true,
        cancelled: false,
        exit_code,
        pdf_path: current_preview_path(&preview_root),
        diagnostics,
        log: lines,
        duration_ms,
    })
}

fn collect_completion_context(
    project_dir: &Path,
    relative: &Path,
    labels: &mut Vec<String>,
    citations: &mut Vec<String>,
    assets: &mut Vec<String>,
) -> Result<(), BridgeError> {
    let current = if relative.as_os_str().is_empty() {
        project_dir.to_path_buf()
    } else {
        project_dir.join(relative)
    };
    let entries = fs::read_dir(&current).map_err(|error| {
        BridgeError::new(
            "latex_filesystem_error",
            format!("无法扫描项目文件：{error}"),
        )
    })?;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if matches!(
            name.as_str(),
            ".build" | "node_modules" | "__pycache__" | "target"
        ) || name.starts_with('.')
            || (relative.as_os_str().is_empty() && name == "project.json")
        {
            continue;
        }
        let entry_relative = relative.join(&name);
        let file_type = match entry.file_type() {
            Ok(file_type) => file_type,
            Err(_) => continue,
        };
        if file_type.is_dir() {
            collect_completion_context(project_dir, &entry_relative, labels, citations, assets)?;
            continue;
        }
        if !file_type.is_file() {
            continue;
        }
        let extension = entry_relative
            .extension()
            .and_then(|value| value.to_str())
            .map(str::to_ascii_lowercase)
            .unwrap_or_default();
        if ASSET_EXTENSIONS.contains(&extension.as_str()) {
            assets.push(wire_path(&entry_relative));
            continue;
        }
        if extension == "tex" || extension == "bst" {
            if let Ok(bytes) = fs::read(project_dir.join(&entry_relative))
                && bytes.len() as u64 <= MAX_TEXT_FILE_BYTES
            {
                let content = String::from_utf8_lossy(&bytes);
                collect_braced_values(&content, "\\label{", labels);
            }
        } else if extension == "bib"
            && let Ok(bytes) = fs::read(project_dir.join(&entry_relative))
            && bytes.len() as u64 <= MAX_TEXT_FILE_BYTES
        {
            let content = String::from_utf8_lossy(&bytes);
            collect_bib_keys(&content, citations);
        }
    }
    Ok(())
}

fn collect_braced_values(content: &str, needle: &str, output: &mut Vec<String>) {
    let mut rest = content;
    while let Some(index) = rest.find(needle) {
        let value_start = index + needle.len();
        let tail = &rest[value_start..];
        let Some(end) = tail.find('}') else {
            break;
        };
        let value = tail[..end].trim();
        if !value.is_empty() && value.len() <= 128 && !value.contains(['\r', '\n']) {
            output.push(value.to_owned());
        }
        rest = &tail[end + 1..];
    }
}

fn collect_bib_keys(content: &str, output: &mut Vec<String>) {
    for raw in content.lines() {
        let line = raw.trim();
        if !line.starts_with('@') {
            continue;
        }
        let Some((_, rest)) = line.split_once('{') else {
            continue;
        };
        let key = rest
            .split([',', '}', ' ', '\t'])
            .next()
            .unwrap_or_default()
            .trim();
        if !key.is_empty() && key.len() <= 128 {
            output.push(key.to_owned());
        }
    }
}

fn sort_and_dedup(values: &mut Vec<String>) {
    values.sort_by_key(|value| value.to_ascii_lowercase());
    values.dedup();
}

struct ParsedReverseSync {
    input_path: String,
    line: u32,
    x: f64,
    y: f64,
}

fn read_synctex_content(project_dir: &Path) -> Result<String, BridgeError> {
    let synctex_path = project_dir.join(".build").join(PREVIEW_SYNCTEX_NAME);
    if !synctex_path.is_file() {
        return Err(BridgeError::new(
            "synctex_unavailable",
            "当前项目还没有 SyncTeX 数据，请先重新编译一次",
        ));
    }
    let file = File::open(&synctex_path).map_err(|error| {
        BridgeError::new(
            "synctex_read_failed",
            format!("无法打开 SyncTeX 数据：{error}"),
        )
    })?;
    let mut decoder = GzDecoder::new(file);
    let mut content = String::new();
    decoder.read_to_string(&mut content).map_err(|error| {
        BridgeError::new(
            "synctex_read_failed",
            format!("无法解析 SyncTeX 数据：{error}"),
        )
    })?;
    Ok(content)
}

fn resolve_sync_source_path(project_dir: &Path, input_path: &str) -> Result<String, BridgeError> {
    let root = fs::canonicalize(project_dir)
        .map_err(|error| BridgeError::new("latex_filesystem_error", error.to_string()))?;
    let raw = input_path.trim().replace('\\', "/");
    let raw_path = Path::new(&raw);
    let candidate = if raw_path.is_absolute() {
        raw_path.to_path_buf()
    } else {
        root.join(raw_path)
    };
    let canonical = fs::canonicalize(&candidate).map_err(|error| {
        BridgeError::new(
            "synctex_source_missing",
            format!("SyncTeX 指向的源码不存在：{error}"),
        )
    })?;
    let relative = canonical.strip_prefix(&root).map_err(|_| {
        BridgeError::new(
            "synctex_source_outside",
            "SyncTeX 指向的源码不在当前项目目录内",
        )
    })?;
    if relative
        .extension()
        .and_then(|value| value.to_str())
        .is_none_or(|extension| !extension.eq_ignore_ascii_case("tex"))
    {
        return Err(BridgeError::new(
            "synctex_not_tex",
            "该 PDF 位置没有对应到 .tex 源码",
        ));
    }
    Ok(wire_path(relative))
}

fn parse_reverse_sync(
    content: &str,
    target_page: u32,
    target_x: f64,
    target_y: f64,
) -> Option<ParsedReverseSync> {
    let mut inputs = HashMap::<u32, String>::new();
    let mut magnification = 1000.0f64;
    let mut x_offset = 0.0f64;
    let mut y_offset = 0.0f64;
    let mut current_page = 0u32;
    let mut best: Option<(f64, String, u32, f64, f64)> = None;

    for raw in content.lines() {
        let line = raw.trim();
        if let Some(rest) = line.strip_prefix("Input:")
            && let Some((tag, path)) = rest.split_once(':')
            && let Ok(tag) = tag.parse::<u32>()
        {
            inputs.insert(tag, path.to_owned());
            continue;
        }
        if let Some(rest) = line.strip_prefix("Magnification:") {
            if let Ok(value) = rest.trim().parse::<f64>() {
                magnification = value;
            }
            continue;
        }
        if let Some(rest) = line.strip_prefix("X Offset:") {
            if let Ok(value) = rest.trim().parse::<f64>() {
                x_offset = value;
            }
            continue;
        }
        if let Some(rest) = line.strip_prefix("Y Offset:") {
            if let Ok(value) = rest.trim().parse::<f64>() {
                y_offset = value;
            }
            continue;
        }
        if let Some(rest) = line.strip_prefix("Page:") {
            if let Ok(value) = rest.trim().parse::<u32>() {
                current_page = value;
            }
            continue;
        }
        if let Some(rest) = line.strip_prefix('{') {
            if let Ok(value) = rest.trim().parse::<u32>() {
                current_page = value;
            }
            continue;
        }
        if current_page != target_page {
            continue;
        }
        let Some((left, right)) = line.split_once(':') else {
            continue;
        };
        let Some(digit_index) = left.find(|character: char| character.is_ascii_digit()) else {
            continue;
        };
        let Some((tag, record_line)) = left[digit_index..].split_once(',') else {
            continue;
        };
        let (Ok(tag), Ok(record_line)) = (tag.parse::<u32>(), record_line.parse::<u32>()) else {
            continue;
        };
        let Some(input_path) = inputs.get(&tag) else {
            continue;
        };
        let coordinates = right.split(':').next().unwrap_or(right);
        let Some((x, y)) = coordinates.split_once(',') else {
            continue;
        };
        let (Ok(x), Ok(y)) = (x.trim().parse::<f64>(), y.trim().parse::<f64>()) else {
            continue;
        };
        let scale = (magnification / 1000.0) / 65536.0;
        let page_x = (x + x_offset) * scale;
        let page_y = (y + y_offset) * scale;
        let distance = (page_x - target_x).powi(2) + (page_y - target_y).powi(2);
        if best.as_ref().is_none_or(|current| distance < current.0) {
            best = Some((distance, input_path.clone(), record_line, page_x, page_y));
        }
    }

    best.map(|(_, input_path, line, x, y)| ParsedReverseSync {
        input_path,
        line,
        x,
        y,
    })
}

fn build_latex_edit_prompt(
    path: &str,
    start_line: u32,
    end_line: u32,
    original: &str,
    selected_text: &str,
    instruction: &str,
) -> String {
    let instruction = if instruction.is_empty() {
        "请改进这段内容的学术表达，保持事实、引用、公式和 LaTeX 语义不变。"
    } else {
        instruction
    };
    format!(
        "你是 SciBento 的 LaTeX 源码编辑助手。请根据用户在编译后 PDF 中选中的内容，修改指定源码行。\n\
        只返回用于替换这些源码行的完整 LaTeX 内容，不要解释，不要返回 Markdown 代码围栏，不要返回 diff，不要修改指定行范围之外的内容。保留已有引用、标签、公式和命令语义。\n\n\
        文件：{path}\n\
        源码行范围：{start_line}-{end_line}\n\
        PDF 选区文字：\n{selected_text}\n\n\
        修改要求：\n{instruction}\n\n\
        当前源码：\n{original}"
    )
}

fn clean_latex_edit_replacement(value: &str) -> String {
    let mut text = value.trim().to_owned();
    if text.starts_with("```") {
        if let Some(first_newline) = text.find('\n') {
            text = text[first_newline + 1..].to_owned();
        }
        if text.trim_end().ends_with("```") {
            let trimmed = text.trim_end();
            text = trimmed[..trimmed.len() - 3].to_owned();
        }
    }
    text.trim_matches(['\r', '\n']).to_owned()
}

fn collect_compile_fix_sources(
    project_dir: &Path,
    main_file: &str,
    diagnostics: &[LatexDiagnostic],
) -> Result<String, BridgeError> {
    let mut files = Vec::new();
    collect_text_files(project_dir, Path::new(""), &mut files)?;
    let relative_files: Vec<String> = files
        .iter()
        .filter_map(|path| path.strip_prefix(project_dir).ok().map(wire_path))
        .collect();

    let mut ordered = Vec::<String>::new();
    if relative_files.iter().any(|path| path == main_file) {
        ordered.push(main_file.to_owned());
    }
    for diagnostic in diagnostics {
        let raw = diagnostic
            .file
            .as_deref()
            .unwrap_or_default()
            .replace('\\', "/");
        if let Some(matched) = relative_files
            .iter()
            .filter(|path| raw == path.as_str() || raw.ends_with(&format!("/{path}")))
            .max_by_key(|path| path.len())
        {
            ordered.push(matched.clone());
        }
    }
    ordered.extend(relative_files);
    let mut seen = HashSet::new();
    let mut snapshot = String::new();
    let mut total_chars = 0usize;
    const MAX_SOURCE_CHARS: usize = 120_000;
    for path in ordered {
        if !seen.insert(path.clone()) || total_chars >= MAX_SOURCE_CHARS {
            continue;
        }
        let absolute = project_dir.join(Path::new(&path));
        let Ok(content) = fs::read_to_string(&absolute) else {
            continue;
        };
        let remaining = MAX_SOURCE_CHARS.saturating_sub(total_chars);
        let content: String = content
            .replace("\r\n", "\n")
            .chars()
            .take(remaining)
            .collect();
        total_chars += content.chars().count();
        snapshot.push_str(&format!("\n--- 文件：{path} ---\n"));
        for (index, line) in content.lines().enumerate() {
            snapshot.push_str(&format!("{:>5}: {line}\n", index + 1));
        }
    }
    Ok(snapshot)
}

fn collect_text_files(
    project_dir: &Path,
    relative: &Path,
    files: &mut Vec<PathBuf>,
) -> Result<(), BridgeError> {
    let current = if relative.as_os_str().is_empty() {
        project_dir.to_path_buf()
    } else {
        project_dir.join(relative)
    };
    let mut entries: Vec<_> = fs::read_dir(&current)
        .map_err(|error| BridgeError::new("latex_filesystem_error", error.to_string()))?
        .flatten()
        .collect();
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let name = entry.file_name().to_string_lossy().to_string();
        if matches!(
            name.as_str(),
            ".build" | "node_modules" | "__pycache__" | "target"
        ) || name.starts_with('.')
            || (relative.as_os_str().is_empty() && name == "project.json")
        {
            continue;
        }
        let file_type = match entry.file_type() {
            Ok(file_type) => file_type,
            Err(_) => continue,
        };
        let entry_relative = relative.join(&name);
        if file_type.is_dir() {
            collect_text_files(project_dir, &entry_relative, files)?;
        } else if file_type.is_file()
            && entry
                .path()
                .extension()
                .and_then(|value| value.to_str())
                .is_some_and(|extension| {
                    TEXT_EXTENSIONS.contains(&extension.to_ascii_lowercase().as_str())
                })
        {
            files.push(entry.path());
        }
    }
    Ok(())
}

fn build_compile_fix_prompt(
    main_file: &str,
    diagnostics: &[LatexDiagnostic],
    log: &[String],
    sources: &str,
) -> String {
    let diagnostic_text = diagnostics
        .iter()
        .map(|item| {
            let location = match (&item.file, item.line) {
                (Some(file), Some(line)) => format!("{file}:{line}"),
                (Some(file), None) => file.clone(),
                (None, Some(line)) => format!("line {line}"),
                (None, None) => "unknown".to_owned(),
            };
            format!("- [{}] {}: {}", item.severity, location, item.message)
        })
        .collect::<Vec<_>>()
        .join("\n");
    let log_start = log.len().saturating_sub(300);
    let log_text: String = log[log_start..].join("\n").chars().take(40_000).collect();
    format!(
        "你是 SciBento 的 LaTeX 编译修复助手。项目使用 Tectonic（XeTeX）编译。\n\
        请根据编译诊断、日志和项目源码，给出最小且可验证的源码修改。优先使用项目内可改的配置和模板内置字体（如 ctex/Fandol）；不要修改构建目录，不要建议仅靠用户手工安装系统字体来绕过问题，除非项目内确实没有可行修改。\n\n\
        只返回一个 JSON 对象，不要返回 Markdown 代码围栏或解释。JSON 格式必须严格为：\n\
        {{\"summary\":\"简短说明问题和修改\",\"edits\":[{{\"path\":\"相对项目路径\",\"startLine\":1,\"endLine\":1,\"replacement\":\"替换这些行的完整 LaTeX 内容\"}}]}}\n\
        每个 edit 的 startLine/endLine 是包含端点的源码行号，replacement 只写替换内容，不写 JSON 转义之外的额外解释。修改范围必须最小且彼此不能重叠。\n\n\
        主文件：{main_file}\n\n\
        编译诊断：\n{}\n\n\
        编译日志（末尾）：\n{}\n\n\
        项目源码：\n{}",
        if diagnostic_text.is_empty() {
            "（没有结构化诊断，请查看日志）"
        } else {
            diagnostic_text.as_str()
        },
        if log_text.is_empty() {
            "（没有日志）"
        } else {
            log_text.as_str()
        },
        sources
    )
}

#[derive(Debug, Deserialize)]
struct RawCompileFixResponse {
    #[serde(default)]
    summary: String,
    edits: Vec<RawCompileFixEdit>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawCompileFixEdit {
    path: String,
    start_line: u32,
    end_line: u32,
    replacement: String,
}

fn parse_compile_fix_response(
    project_dir: &Path,
    response: &str,
) -> Result<LatexCompileFixProposal, BridgeError> {
    let cleaned = clean_latex_edit_replacement(response);
    let start = cleaned
        .find('{')
        .ok_or_else(|| BridgeError::new("latex_compile_fix_invalid", "Agent 没有返回有效 JSON"))?;
    let end = cleaned
        .rfind('}')
        .ok_or_else(|| BridgeError::new("latex_compile_fix_invalid", "Agent 没有返回完整 JSON"))?;
    if end < start {
        return Err(BridgeError::new(
            "latex_compile_fix_invalid",
            "Agent 返回的 JSON 不完整",
        ));
    }
    let raw: RawCompileFixResponse =
        serde_json::from_str(&cleaned[start..=end]).map_err(|error| {
            BridgeError::new(
                "latex_compile_fix_invalid",
                format!("无法解析编译修复方案：{error}"),
            )
        })?;
    if raw.edits.is_empty() {
        return Err(BridgeError::new(
            "latex_compile_fix_empty",
            "Agent 没有给出可应用的源码修改",
        ));
    }
    if raw.edits.len() > 20 {
        return Err(BridgeError::new(
            "latex_compile_fix_too_many",
            "Agent 返回的修改项过多",
        ));
    }
    let mut edits = Vec::new();
    for item in raw.edits {
        let relative = validate_user_relative_path(&item.path)?;
        ensure_text_extension(&relative)?;
        let absolute = safe_existing_path(project_dir, &relative)?;
        let source = fs::read_to_string(&absolute)
            .map_err(|error| BridgeError::new("latex_edit_read_failed", error.to_string()))?
            .replace("\r\n", "\n");
        let lines: Vec<&str> = source.split('\n').collect();
        if item.start_line == 0
            || item.end_line < item.start_line
            || item.end_line as usize > lines.len()
        {
            return Err(BridgeError::new(
                "latex_compile_fix_range_invalid",
                format!("{} 的修改行号范围无效", wire_path(&relative)),
            ));
        }
        let original = lines[(item.start_line - 1) as usize..item.end_line as usize].join("\n");
        let replacement = item.replacement.replace("\r\n", "\n");
        if original != replacement {
            edits.push(LatexEditProposal {
                path: wire_path(&relative),
                start_line: item.start_line,
                end_line: item.end_line,
                original,
                replacement,
            });
        }
    }
    if edits.is_empty() {
        return Err(BridgeError::new(
            "latex_compile_fix_empty",
            "Agent 返回的修改与当前源码相同",
        ));
    }
    validate_non_overlapping_edits(&edits)?;
    let summary = raw.summary.trim();
    Ok(LatexCompileFixProposal {
        summary: if summary.is_empty() {
            "Agent 已生成编译修复".to_owned()
        } else {
            summary.to_owned()
        },
        edits,
    })
}

fn validate_non_overlapping_edits(edits: &[LatexEditProposal]) -> Result<(), BridgeError> {
    let mut by_path = BTreeMap::<&str, Vec<(u32, u32)>>::new();
    for edit in edits {
        by_path
            .entry(edit.path.as_str())
            .or_default()
            .push((edit.start_line, edit.end_line));
    }
    for (path, mut ranges) in by_path {
        ranges.sort_unstable();
        for pair in ranges.windows(2) {
            if pair[1].0 <= pair[0].1 {
                return Err(BridgeError::new(
                    "latex_compile_fix_overlap",
                    format!("{path} 的修改行范围发生重叠"),
                ));
            }
        }
    }
    Ok(())
}

fn apply_compile_fix_edits(
    manager: &LatexManager,
    project_id: &str,
    edits: Vec<LatexEditProposal>,
) -> Result<(), BridgeError> {
    if edits.is_empty() {
        return Err(BridgeError::new(
            "latex_compile_fix_empty",
            "没有可应用的修改",
        ));
    }
    if edits.len() > 20 {
        return Err(BridgeError::new("latex_compile_fix_too_many", "修改项过多"));
    }
    validate_non_overlapping_edits(&edits)?;
    let project_dir = manager.project_dir(project_id)?;
    let mut grouped = BTreeMap::<String, Vec<LatexEditProposal>>::new();
    for edit in edits {
        grouped.entry(edit.path.clone()).or_default().push(edit);
    }
    let mut prepared = Vec::<(String, Vec<u8>, String)>::new();
    for (path, mut file_edits) in grouped {
        let relative = validate_user_relative_path(&path)?;
        ensure_text_extension(&relative)?;
        let absolute = safe_existing_path(&project_dir, &relative)?;
        let raw = fs::read_to_string(&absolute)
            .map_err(|error| BridgeError::new("latex_edit_read_failed", error.to_string()))?;
        let source = raw.replace("\r\n", "\n");
        let original_lines: Vec<&str> = source.split('\n').collect();
        file_edits.sort_by_key(|edit| std::cmp::Reverse(edit.start_line));
        let mut next_start = u32::MAX;
        for edit in &file_edits {
            if edit.start_line == 0
                || edit.end_line < edit.start_line
                || edit.end_line as usize > original_lines.len()
                || edit.end_line >= next_start
            {
                return Err(BridgeError::new(
                    "latex_compile_fix_range_invalid",
                    format!("{path} 的修改行号范围无效"),
                ));
            }
            let current =
                original_lines[(edit.start_line - 1) as usize..edit.end_line as usize].join("\n");
            if current != edit.original.replace("\r\n", "\n") {
                return Err(BridgeError::new(
                    "latex_compile_fix_stale",
                    format!("{path} 在生成修改后已发生变化，请重新修复"),
                ));
            }
            next_start = edit.start_line;
        }
        let mut lines: Vec<String> = source.split('\n').map(str::to_owned).collect();
        for edit in file_edits {
            let replacement: Vec<String> = edit
                .replacement
                .replace("\r\n", "\n")
                .split('\n')
                .map(str::to_owned)
                .collect();
            lines.splice(
                (edit.start_line - 1) as usize..edit.end_line as usize,
                replacement,
            );
        }
        prepared.push((wire_path(&relative), raw.into_bytes(), lines.join("\n")));
    }
    review::apply_fix(manager, project_id, prepared)?;
    touch_project(manager, project_id)?;
    Ok(())
}

fn parse_forward_sync(
    content: &str,
    project_file: &str,
    target_line: u32,
) -> Option<LatexForwardSync> {
    let requested = project_file
        .replace('\\', "/")
        .trim_start_matches("./")
        .to_owned();
    let mut tags = std::collections::HashSet::new();
    let mut magnification = 1000.0f64;
    let mut x_offset = 0.0f64;
    let mut y_offset = 0.0f64;
    let mut current_page = 0u32;
    let mut best: Option<(u32, u8, u32, u32, i64, i64)> = None;

    for raw in content.lines() {
        let line = raw.trim();
        if let Some(rest) = line.strip_prefix("Input:")
            && let Some((tag, path)) = rest.split_once(':')
            && let Ok(tag) = tag.parse::<u32>()
        {
            let normalized = path.replace('\\', "/");
            let normalized = normalized.trim_start_matches("./");
            if !normalized.is_empty()
                && (normalized == requested || normalized.ends_with(&format!("/{requested}")))
            {
                tags.insert(tag);
            }
            continue;
        }
        if let Some(rest) = line.strip_prefix("Magnification:") {
            if let Ok(value) = rest.trim().parse::<f64>() {
                magnification = value;
            }
            continue;
        }
        if let Some(rest) = line.strip_prefix("X Offset:") {
            if let Ok(value) = rest.trim().parse::<f64>() {
                x_offset = value;
            }
            continue;
        }
        if let Some(rest) = line.strip_prefix("Y Offset:") {
            if let Ok(value) = rest.trim().parse::<f64>() {
                y_offset = value;
            }
            continue;
        }
        if let Some(rest) = line.strip_prefix("Page:") {
            if let Ok(value) = rest.trim().parse::<u32>() {
                current_page = value;
            }
            continue;
        }
        if let Some(rest) = line.strip_prefix('{') {
            if let Ok(value) = rest.trim().parse::<u32>() {
                current_page = value;
            }
            continue;
        }
        if current_page == 0 || tags.is_empty() {
            continue;
        }
        let Some((left, right)) = line.split_once(':') else {
            continue;
        };
        let Some(digit_index) = left.find(|character: char| character.is_ascii_digit()) else {
            continue;
        };
        let Some((tag, record_line)) = left[digit_index..].split_once(',') else {
            continue;
        };
        let (Ok(tag), Ok(record_line)) = (tag.parse::<u32>(), record_line.parse::<u32>()) else {
            continue;
        };
        if !tags.contains(&tag) {
            continue;
        }
        let coordinates = right.split(':').next().unwrap_or(right);
        let Some((x, y)) = coordinates.split_once(',') else {
            continue;
        };
        let (Ok(x), Ok(y)) = (x.trim().parse::<i64>(), y.trim().parse::<i64>()) else {
            continue;
        };
        let difference = record_line.abs_diff(target_line);
        let priority = if record_line == target_line {
            0
        } else if record_line <= target_line {
            1
        } else {
            2
        };
        let candidate = (difference, priority, current_page, record_line, x, y);
        if best
            .as_ref()
            .is_none_or(|current| (candidate.0, candidate.1) < (current.0, current.1))
        {
            best = Some(candidate);
        }
    }

    let (_, _, page, line, x, y) = best?;
    let scale = (magnification / 1000.0) / 65536.0;
    Some(LatexForwardSync {
        page,
        x: (x as f64 + x_offset) * scale,
        y: (y as f64 + y_offset) * scale,
        line,
    })
}

fn validate_zip_destination(raw_path: &str) -> Result<PathBuf, BridgeError> {
    let trimmed = raw_path.trim();
    if trimmed.is_empty() {
        return Err(BridgeError::new(
            "invalid_latex_archive_path",
            "导出路径不能为空",
        ));
    }
    let path = PathBuf::from(trimmed);
    if !has_extension(&path, "zip") {
        return Err(BridgeError::new(
            "invalid_latex_archive_path",
            "项目压缩包必须使用 .zip 扩展名",
        ));
    }
    Ok(path)
}

fn has_extension(path: &Path, expected: &str) -> bool {
    path.extension()
        .and_then(|value| value.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case(expected))
}

fn is_importable_extension(relative: &Path) -> bool {
    let extension = relative
        .extension()
        .and_then(|value| value.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    TEXT_EXTENSIONS.contains(&extension.as_str())
        || ASSET_EXTENSIONS.contains(&extension.as_str())
        || matches!(
            extension.as_str(),
            "yaml"
                | "yml"
                | "toml"
                | "xml"
                | "lua"
                | "bbx"
                | "cbx"
                | "lbx"
                | "def"
                | "cfg"
                | "clo"
                | "ist"
                | "tikz"
                | "pgf"
                | "bbl"
                | "webp"
                | "bmp"
                | "gif"
                | "ris"
                | "bibtex"
                | "csv"
                | "tsv"
                | "json"
                | "xlsx"
                | "dat"
                | "parquet"
                | "npy"
                | "npz"
                | "mat"
                | "h5"
                | "hdf5"
                | "py"
                | "r"
                | "m"
                | "ipynb"
                | "jl"
                | "svg"
                | "tiff"
                | "tif"
                | "otf"
                | "ttf"
        )
}

fn export_directory<W: Write + io::Seek>(
    writer: &mut ZipWriter<W>,
    options: SimpleFileOptions,
    project_dir: &Path,
    relative: &Path,
    exported: &mut usize,
    total_bytes: &mut u64,
) -> Result<(), BridgeError> {
    let current = if relative.as_os_str().is_empty() {
        project_dir.to_path_buf()
    } else {
        project_dir.join(relative)
    };
    let mut entries: Vec<_> = fs::read_dir(&current)
        .map_err(|error| {
            BridgeError::new("latex_export_error", format!("无法读取项目目录：{error}"))
        })?
        .collect::<io::Result<_>>()
        .map_err(|e| BridgeError::new("latex_export_error", e.to_string()))?;
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let name = entry.file_name().to_string_lossy().to_string();
        if matches!(
            name.as_str(),
            ".build" | "node_modules" | "__pycache__" | "target"
        ) || name.starts_with('.')
            || (relative.as_os_str().is_empty() && name == "project.json")
        {
            continue;
        }
        let entry_relative = relative.join(&name);
        let file_type = entry
            .file_type()
            .map_err(|e| BridgeError::new("latex_export_error", e.to_string()))?;
        if file_type.is_symlink() || entry.file_name().to_str().is_none() || name.contains('\\') {
            return Err(BridgeError::new(
                "latex_export_error",
                format!("无法安全打包 {name}"),
            ));
        }
        if file_type.is_dir() {
            export_directory(
                writer,
                options,
                project_dir,
                &entry_relative,
                exported,
                total_bytes,
            )?;
            continue;
        }
        if !file_type.is_file() {
            continue;
        }
        let metadata = entry.metadata().map_err(|error| {
            BridgeError::new("latex_export_error", format!("无法读取文件信息：{error}"))
        })?;
        *total_bytes = total_bytes.saturating_add(metadata.len());
        if metadata.len() > MAX_ASSET_BYTES || *total_bytes > MAX_ARCHIVE_BYTES {
            return Err(BridgeError::new(
                "latex_export_too_large",
                "项目文件超过 200 MB 限制",
            ));
        }
        *exported += 1;
        if *exported >= MAX_ARCHIVE_ENTRIES {
            return Err(BridgeError::new(
                "latex_export_too_large",
                "项目文件数量过多",
            ));
        }
        let archive_name = wire_path(&entry_relative);
        if !is_importable_extension(&entry_relative)
            || validate_user_relative_path(&archive_name)? != entry_relative
            || archive_name.len() > 65535
        {
            return Err(BridgeError::new(
                "latex_export_error",
                format!("无法回导附件 {archive_name}，未覆盖原压缩包"),
            ));
        }
        writer.start_file(archive_name, options).map_err(|error| {
            BridgeError::new("latex_export_error", format!("无法写入压缩包：{error}"))
        })?;
        let mut input = File::open(entry.path()).map_err(|error| {
            BridgeError::new("latex_export_error", format!("无法读取项目文件：{error}"))
        })?;
        io::copy(&mut input, writer).map_err(|error| {
            BridgeError::new("latex_export_error", format!("无法写入压缩包：{error}"))
        })?;
    }
    Ok(())
}

fn prepare_archive_destination(
    project_dir: &Path,
    relative: &Path,
) -> Result<PathBuf, BridgeError> {
    let root = fs::canonicalize(project_dir)
        .map_err(|error| BridgeError::new("latex_filesystem_error", error.to_string()))?;
    let file_name = relative
        .file_name()
        .ok_or_else(|| BridgeError::new("invalid_latex_archive", "压缩包条目缺少文件名"))?;
    let parent_relative = relative.parent().unwrap_or_else(|| Path::new(""));
    let parent = project_dir.join(parent_relative);
    fs::create_dir_all(&parent).map_err(|error| {
        BridgeError::new("latex_import_error", format!("无法创建解压目录：{error}"))
    })?;
    let canonical_parent = fs::canonicalize(&parent)
        .map_err(|error| BridgeError::new("latex_import_error", error.to_string()))?;
    if !canonical_parent.starts_with(&root) {
        return Err(BridgeError::new(
            "invalid_latex_path",
            "压缩包条目超出项目目录",
        ));
    }
    Ok(canonical_parent.join(file_name))
}

fn first_tex_file(project_dir: &Path) -> Option<String> {
    fn visit(
        root: &Path,
        nodes: &[LatexFileNode],
        fallback: &mut Option<String>,
    ) -> Option<String> {
        for node in nodes {
            if node.kind == "file" && node.name.to_ascii_lowercase().ends_with(".tex") {
                fallback.get_or_insert_with(|| node.path.clone());
                if manuscripts::is_entry(&root.join(&node.path)) {
                    return Some(node.path.clone());
                }
            }
            if let Some(found) = visit(root, &node.children, fallback) {
                return Some(found);
            }
        }
        None
    }
    let mut fallback = None;
    visit(
        project_dir,
        &read_file_tree(project_dir, Path::new("")).ok()?,
        &mut fallback,
    )
    .or(fallback)
}

fn read_project_meta(directory: &Path) -> Result<StoredProject, BridgeError> {
    let path = directory.join("project.json");
    let bytes = fs::read(&path).map_err(|error| {
        BridgeError::new(
            "latex_project_error",
            format!("无法读取项目元数据：{error}"),
        )
    })?;
    serde_json::from_slice(&bytes).map_err(|error| {
        BridgeError::new("latex_project_error", format!("项目元数据损坏：{error}"))
    })
}

fn touch_project(manager: &LatexManager, project_id: &str) -> Result<(), BridgeError> {
    let mut project = manager.load_meta(project_id)?;
    manager.save_meta(&mut project)
}

fn normalize_batch_entries(paths: &[String]) -> Result<Vec<(String, PathBuf)>, BridgeError> {
    if paths.is_empty() {
        return Err(BridgeError::new(
            "invalid_latex_selection",
            "请至少选择一个文件或文件夹",
        ));
    }
    let mut entries = Vec::with_capacity(paths.len());
    for path in paths {
        let relative = validate_user_relative_path(path)?;
        entries.push((wire_path(&relative), relative));
    }
    entries.sort_by(|left, right| {
        left.0
            .matches('/')
            .count()
            .cmp(&right.0.matches('/').count())
            .then_with(|| left.0.cmp(&right.0))
    });
    let mut normalized = Vec::new();
    for entry in entries {
        if normalized
            .iter()
            .any(|(parent, _): &(String, PathBuf)| path_contains(&entry.0, parent))
        {
            continue;
        }
        normalized.push(entry);
    }
    normalized.sort_by(|left, right| left.0.cmp(&right.0));
    Ok(normalized)
}

fn resolve_target_directory(
    project_dir: &Path,
    target_directory: &str,
) -> Result<PathBuf, BridgeError> {
    if target_directory.trim().is_empty() {
        return fs::canonicalize(project_dir)
            .map_err(|error| BridgeError::new("latex_filesystem_error", error.to_string()));
    }
    let relative = validate_user_relative_path(target_directory)?;
    let target = safe_existing_path(project_dir, &relative)?;
    if !target.is_dir() {
        return Err(BridgeError::new(
            "invalid_latex_path",
            "粘贴或移动目标不是文件夹",
        ));
    }
    Ok(target)
}

fn delete_entries_internal(
    manager: &LatexManager,
    project_id: &str,
    paths: Vec<String>,
) -> Result<LatexEntryMutation, BridgeError> {
    let project_dir = manager.project_dir(project_id)?;
    let meta = manager.load_meta(project_id)?;
    let entries = normalize_batch_entries(&paths)?;
    let mut targets = Vec::with_capacity(entries.len());
    for (wire, relative) in entries {
        let absolute = safe_existing_path(&project_dir, &relative)?;
        let is_directory = absolute.is_dir();
        manager.protect_other_entries(project_id, &absolute)?;
        if wire == meta.main_file || (is_directory && path_contains(&meta.main_file, &wire)) {
            return Err(BridgeError::new(
                "latex_main_file_protected",
                "主文件及其所在目录不能删除",
            ));
        }
        targets.push((wire, absolute, is_directory));
    }
    let mut removed = Vec::with_capacity(targets.len());
    for (wire, absolute, is_directory) in targets {
        if is_directory {
            fs::remove_dir_all(&absolute).map_err(|error| {
                BridgeError::new("latex_filesystem_error", format!("无法删除文件夹：{error}"))
            })?;
        } else {
            fs::remove_file(&absolute).map_err(|error| {
                BridgeError::new("latex_filesystem_error", format!("无法删除文件：{error}"))
            })?;
        }
        removed.push(RemovedReference {
            path: wire,
            is_directory,
        });
    }
    let updated_references = prune_project_references(&project_dir, &removed)?;
    touch_project(manager, project_id)?;
    Ok(LatexEntryMutation {
        paths: removed.into_iter().map(|item| item.path).collect(),
        updated_references,
    })
}

fn move_entries_internal(
    manager: &LatexManager,
    project_id: &str,
    paths: Vec<String>,
    target_directory: &str,
) -> Result<LatexEntryMutation, BridgeError> {
    let project_dir = manager.project_dir(project_id)?;
    let root = fs::canonicalize(&project_dir)
        .map_err(|error| BridgeError::new("latex_filesystem_error", error.to_string()))?;
    let meta = manager.load_meta(project_id)?;
    let entries = normalize_batch_entries(&paths)?;
    let target_dir = resolve_target_directory(&project_dir, target_directory)?;
    let mut planned = HashSet::new();
    let mut moves = Vec::new();
    for (old_wire, relative) in entries {
        let old_absolute = safe_existing_path(&project_dir, &relative)?;
        let is_directory = old_absolute.is_dir();
        manager.protect_other_entries(project_id, &old_absolute)?;
        if old_wire == meta.main_file || (is_directory && path_contains(&meta.main_file, &old_wire))
        {
            return Err(BridgeError::new(
                "latex_main_file_protected",
                "主文件及其所在目录不能移动",
            ));
        }
        if old_absolute.parent() == Some(target_dir.as_path()) {
            continue;
        }
        if is_directory && target_dir.starts_with(&old_absolute) {
            return Err(BridgeError::new(
                "invalid_latex_path",
                "不能把文件夹移动到自身或其子目录",
            ));
        }
        let file_name = old_absolute
            .file_name()
            .ok_or_else(|| BridgeError::new("invalid_latex_path", "待移动项缺少名称"))?;
        let destination = target_dir.join(file_name);
        if destination.exists() || !planned.insert(destination.clone()) {
            return Err(BridgeError::new(
                "latex_path_exists",
                format!("目标位置已存在 {}", file_name.to_string_lossy()),
            ));
        }
        let new_relative = destination
            .strip_prefix(&root)
            .map_err(|_| BridgeError::new("invalid_latex_path", "移动目标超出项目目录"))?;
        let new_wire = wire_path(new_relative);
        moves.push((old_absolute, destination, old_wire, new_wire, is_directory));
    }

    for (old_absolute, destination, _, _, _) in &moves {
        fs::rename(old_absolute, destination).map_err(|error| {
            BridgeError::new(
                "latex_filesystem_error",
                format!("无法移动项目文件：{error}"),
            )
        })?;
    }
    let rewrites: Vec<_> = moves
        .iter()
        .map(
            |(_, _, old_path, new_path, is_directory)| ReferenceRewrite {
                old_path: old_path.clone(),
                new_path: new_path.clone(),
                is_directory: *is_directory,
            },
        )
        .collect();
    let updated_references = rewrite_project_references(&project_dir, &rewrites)?;
    touch_project(manager, project_id)?;
    Ok(LatexEntryMutation {
        paths: moves
            .into_iter()
            .map(|(_, _, _, new_path, _)| new_path)
            .collect(),
        updated_references,
    })
}

fn copy_entries_internal(
    manager: &LatexManager,
    project_id: &str,
    paths: Vec<String>,
    target_directory: &str,
) -> Result<LatexEntryMutation, BridgeError> {
    let project_dir = manager.project_dir(project_id)?;
    let root = fs::canonicalize(&project_dir)
        .map_err(|error| BridgeError::new("latex_filesystem_error", error.to_string()))?;
    let entries = normalize_batch_entries(&paths)?;
    let target_dir = resolve_target_directory(&project_dir, target_directory)?;
    let mut copied_paths = Vec::new();
    let mut total_bytes = 0u64;
    for (_, relative) in entries {
        let source = safe_existing_path(&project_dir, &relative)?;
        if source.is_dir() && target_dir.starts_with(&source) {
            return Err(BridgeError::new(
                "invalid_latex_path",
                "不能把文件夹复制到自身或其子目录",
            ));
        }
        let file_name = source
            .file_name()
            .ok_or_else(|| BridgeError::new("invalid_latex_path", "待复制项缺少名称"))?;
        let destination = unique_copy_destination(&target_dir, file_name);
        copy_entry_recursive(&source, &destination, &mut total_bytes)?;
        let canonical_destination = fs::canonicalize(&destination)
            .map_err(|error| BridgeError::new("latex_filesystem_error", error.to_string()))?;
        let new_relative = canonical_destination
            .strip_prefix(&root)
            .map_err(|_| BridgeError::new("invalid_latex_path", "复制目标超出项目目录"))?;
        copied_paths.push(wire_path(new_relative));
    }
    touch_project(manager, project_id)?;
    Ok(LatexEntryMutation {
        paths: copied_paths,
        updated_references: 0,
    })
}

fn unique_copy_destination(target_dir: &Path, file_name: &std::ffi::OsStr) -> PathBuf {
    let original = file_name.to_string_lossy();
    let path = Path::new(original.as_ref());
    let stem = path
        .file_stem()
        .and_then(|value| value.to_str())
        .unwrap_or(original.as_ref());
    let extension = path.extension().and_then(|value| value.to_str());
    for counter in 1u32.. {
        let suffix = if counter == 1 {
            "-copy".to_owned()
        } else {
            format!("-copy-{counter}")
        };
        let candidate_name = match extension {
            Some(extension) => format!("{stem}{suffix}.{extension}"),
            None => format!("{stem}{suffix}"),
        };
        let candidate = target_dir.join(candidate_name);
        if !candidate.exists() {
            return candidate;
        }
    }
    unreachable!("copy suffix search is unbounded")
}

fn copy_entry_recursive(
    source: &Path,
    destination: &Path,
    total_bytes: &mut u64,
) -> Result<(), BridgeError> {
    let metadata = fs::symlink_metadata(source)
        .map_err(|error| BridgeError::new("latex_copy_error", error.to_string()))?;
    if metadata.file_type().is_symlink() {
        return Err(BridgeError::new("latex_copy_error", "不支持复制符号链接"));
    }
    if metadata.is_file() {
        if metadata.len() > MAX_ASSET_BYTES
            || total_bytes.saturating_add(metadata.len()) > MAX_ARCHIVE_BYTES
        {
            return Err(BridgeError::new(
                "latex_copy_too_large",
                "复制的项目文件超过大小限制",
            ));
        }
        fs::copy(source, destination).map_err(|error| {
            BridgeError::new("latex_copy_error", format!("无法复制文件：{error}"))
        })?;
        *total_bytes = total_bytes.saturating_add(metadata.len());
        return Ok(());
    }
    if !metadata.is_dir() {
        return Err(BridgeError::new(
            "latex_copy_error",
            "仅支持复制普通文件或文件夹",
        ));
    }
    fs::create_dir_all(destination).map_err(|error| {
        BridgeError::new("latex_copy_error", format!("无法创建目标文件夹：{error}"))
    })?;
    for entry in fs::read_dir(source)
        .map_err(|error| BridgeError::new("latex_copy_error", error.to_string()))?
        .flatten()
    {
        let name = entry.file_name();
        let name_text = name.to_string_lossy();
        if name_text == ".build" || name_text.starts_with('.') {
            continue;
        }
        copy_entry_recursive(&entry.path(), &destination.join(&name), total_bytes)?;
    }
    Ok(())
}

fn prepare_asset_directory(project_dir: &Path, directory: &str) -> Result<PathBuf, BridgeError> {
    let directory = if directory.trim().is_empty() {
        "figures".to_owned()
    } else {
        directory.to_owned()
    };
    let relative_dir = validate_user_relative_path(&directory)?;
    let absolute_dir = safe_new_path(project_dir, &relative_dir)?;
    if absolute_dir.exists() && !absolute_dir.is_dir() {
        return Err(BridgeError::new(
            "invalid_latex_path",
            "资源导入目标不是文件夹",
        ));
    }
    fs::create_dir_all(&absolute_dir).map_err(|error| {
        BridgeError::new(
            "latex_filesystem_error",
            format!("无法创建资源目录：{error}"),
        )
    })?;
    Ok(absolute_dir)
}

fn unique_asset_destination(directory: &Path, stem: &str, extension: &str) -> PathBuf {
    let mut destination = directory.join(format!("{stem}.{extension}"));
    let mut counter = 2;
    while destination.exists() {
        destination = directory.join(format!("{stem}-{counter}.{extension}"));
        counter += 1;
    }
    destination
}

fn unique_project_destination(directory: &Path, file_name: &str) -> PathBuf {
    let initial = directory.join(file_name);
    if !initial.exists() {
        return initial;
    }
    let path = Path::new(file_name);
    let stem = path
        .file_stem()
        .and_then(|value| value.to_str())
        .unwrap_or(file_name);
    let extension = path.extension().and_then(|value| value.to_str());
    for counter in 2u32.. {
        let candidate = match extension {
            Some(extension) => directory.join(format!("{stem}-{counter}.{extension}")),
            None => directory.join(format!("{stem}-{counter}")),
        };
        if !candidate.exists() {
            return candidate;
        }
    }
    unreachable!("project file suffix search is unbounded")
}

fn safe_project_file_name(file_name: &str) -> Result<String, BridgeError> {
    let basename = Path::new(file_name.trim())
        .file_name()
        .and_then(|value| value.to_str())
        .ok_or_else(|| BridgeError::new("invalid_latex_path", "文件名无效"))?;
    let sanitized: String = basename
        .chars()
        .map(|character| {
            if character.is_control()
                || matches!(
                    character,
                    '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*'
                )
            {
                '-'
            } else {
                character
            }
        })
        .collect();
    let sanitized = sanitized.trim().trim_end_matches([' ', '.']);
    if sanitized.is_empty() || sanitized == "." || sanitized == ".." {
        return Err(BridgeError::new("invalid_latex_path", "文件名无效"));
    }
    Ok(sanitized.to_owned())
}

fn relative_project_path(project_dir: &Path, destination: &Path) -> Result<String, BridgeError> {
    let root = fs::canonicalize(project_dir)
        .map_err(|error| BridgeError::new("latex_filesystem_error", error.to_string()))?;
    let relative = destination
        .strip_prefix(&root)
        .map_err(|_| BridgeError::new("invalid_latex_path", "资源路径超出项目目录"))?;
    Ok(wire_path(relative))
}

fn safe_asset_stem(stem: &str) -> String {
    let sanitized: String = stem
        .trim()
        .chars()
        .map(|character| {
            if character.is_control()
                || matches!(
                    character,
                    '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*'
                )
            {
                '-'
            } else {
                character
            }
        })
        .collect();
    let sanitized = sanitized.trim().trim_end_matches([' ', '.']);
    if sanitized.is_empty() {
        "pasted-image".to_owned()
    } else {
        sanitized.to_owned()
    }
}

fn asset_signature_matches(extension: &str, bytes: &[u8]) -> bool {
    match extension {
        "png" => bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]),
        "jpg" | "jpeg" => bytes.starts_with(&[0xff, 0xd8, 0xff]),
        "pdf" => bytes.starts_with(b"%PDF-"),
        "eps" => bytes.starts_with(b"%!PS"),
        _ => false,
    }
}

fn asset_file_signature_matches(path: &Path, extension: &str) -> Result<bool, BridgeError> {
    let mut file = File::open(path)
        .map_err(|error| BridgeError::new("latex_asset_error", error.to_string()))?;
    let mut header = [0u8; 8];
    let read = file
        .read(&mut header)
        .map_err(|error| BridgeError::new("latex_asset_error", error.to_string()))?;
    let bytes = &header[..read];
    Ok(match extension {
        "png" | "jpg" | "jpeg" => asset_signature_matches(extension, bytes),
        "pdf" => bytes.starts_with(b"%PDF-"),
        "eps" => bytes.starts_with(b"%!PS"),
        _ => false,
    })
}

fn find_duplicate_asset(
    project_dir: &Path,
    expected_size: u64,
    expected_hash: &str,
) -> Result<Option<String>, BridgeError> {
    find_duplicate_asset_in_dir(project_dir, Path::new(""), expected_size, expected_hash)
}

fn find_duplicate_asset_in_dir(
    project_dir: &Path,
    relative: &Path,
    expected_size: u64,
    expected_hash: &str,
) -> Result<Option<String>, BridgeError> {
    let current = if relative.as_os_str().is_empty() {
        project_dir.to_path_buf()
    } else {
        project_dir.join(relative)
    };
    for entry in fs::read_dir(&current)
        .map_err(|error| BridgeError::new("latex_filesystem_error", error.to_string()))?
        .flatten()
    {
        let name = entry.file_name().to_string_lossy().to_string();
        if matches!(
            name.as_str(),
            ".build" | "node_modules" | "__pycache__" | "target"
        ) || name.starts_with('.')
            || (relative.as_os_str().is_empty() && name == "project.json")
        {
            continue;
        }
        let file_type = match entry.file_type() {
            Ok(file_type) => file_type,
            Err(_) => continue,
        };
        let entry_relative = relative.join(&name);
        if file_type.is_dir() {
            if let Some(found) = find_duplicate_asset_in_dir(
                project_dir,
                &entry_relative,
                expected_size,
                expected_hash,
            )? {
                return Ok(Some(found));
            }
            continue;
        }
        if !file_type.is_file() {
            continue;
        }
        let extension = entry
            .path()
            .extension()
            .and_then(|value| value.to_str())
            .map(str::to_ascii_lowercase)
            .unwrap_or_default();
        if !ASSET_EXTENSIONS.contains(&extension.as_str()) {
            continue;
        }
        let metadata = match entry.metadata() {
            Ok(metadata) => metadata,
            Err(_) => continue,
        };
        if metadata.len() != expected_size {
            continue;
        }
        if sha256_file(&entry.path()).ok().as_deref() == Some(expected_hash) {
            return Ok(Some(wire_path(&entry_relative)));
        }
    }
    Ok(None)
}

fn sha256_bytes(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex::encode(hasher.finalize())
}

fn sha256_file(path: &Path) -> io::Result<String> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(hex::encode(hasher.finalize()))
}

fn rewrite_project_references(
    project_dir: &Path,
    rewrites: &[ReferenceRewrite],
) -> Result<usize, BridgeError> {
    if rewrites.is_empty() {
        return Ok(0);
    }
    let mut files = Vec::new();
    collect_reference_files(project_dir, Path::new(""), &mut files)?;
    let mut updated_references = 0usize;
    for file in files {
        let Ok(content) = fs::read_to_string(&file) else {
            continue;
        };
        let (next, changed) = rewrite_latex_reference_text(&content, rewrites);
        if changed > 0 {
            write_file(&file, next.as_bytes())?;
            updated_references += changed;
        }
    }
    Ok(updated_references)
}

fn prune_project_references(
    project_dir: &Path,
    removed: &[RemovedReference],
) -> Result<usize, BridgeError> {
    if removed.is_empty() {
        return Ok(0);
    }
    let mut files = Vec::new();
    collect_reference_files(project_dir, Path::new(""), &mut files)?;
    let mut updated_references = 0usize;
    for file in files {
        let Ok(content) = fs::read_to_string(&file) else {
            continue;
        };
        let (next, changed) = prune_latex_reference_text(&content, removed);
        if changed > 0 {
            write_file(&file, next.as_bytes())?;
            updated_references += changed;
        }
    }
    Ok(updated_references)
}

fn collect_reference_files(
    project_dir: &Path,
    relative: &Path,
    files: &mut Vec<PathBuf>,
) -> Result<(), BridgeError> {
    let current = if relative.as_os_str().is_empty() {
        project_dir.to_path_buf()
    } else {
        project_dir.join(relative)
    };
    for entry in fs::read_dir(&current)
        .map_err(|error| BridgeError::new("latex_filesystem_error", error.to_string()))?
        .flatten()
    {
        let name = entry.file_name().to_string_lossy().to_string();
        if matches!(
            name.as_str(),
            ".build" | "node_modules" | "__pycache__" | "target"
        ) || name.starts_with('.')
            || (relative.as_os_str().is_empty() && name == "project.json")
        {
            continue;
        }
        let file_type = match entry.file_type() {
            Ok(file_type) => file_type,
            Err(_) => continue,
        };
        if file_type.is_dir() {
            collect_reference_files(project_dir, &relative.join(&name), files)?;
        } else if file_type.is_file()
            && entry
                .path()
                .extension()
                .and_then(|value| value.to_str())
                .is_some_and(|extension| extension.eq_ignore_ascii_case("tex"))
        {
            files.push(entry.path());
        }
    }
    Ok(())
}

enum ArgumentEdit {
    Keep,
    Replace(String),
    Remove,
}

fn is_latex_path_command(command: &str) -> bool {
    matches!(
        command,
        "input"
            | "include"
            | "subfile"
            | "includegraphics"
            | "bibliography"
            | "addbibresource"
            | "bibliographystyle"
            | "documentclass"
    )
}

fn transform_latex_path_commands<F>(content: &str, mut transform: F) -> (String, usize)
where
    F: FnMut(&str, &str) -> ArgumentEdit,
{
    let bytes = content.as_bytes();
    let mut output = String::with_capacity(content.len());
    let mut cursor = 0usize;
    let mut changed = 0usize;
    while cursor < content.len() {
        let Some(relative) = content[cursor..].find('\\') else {
            output.push_str(&content[cursor..]);
            break;
        };
        let start = cursor + relative;
        let mut command_end = start + 1;
        while command_end < bytes.len() && bytes[command_end].is_ascii_alphabetic() {
            command_end += 1;
        }
        let command = &content[start + 1..command_end];
        if !is_latex_path_command(command) {
            output.push_str(&content[cursor..command_end]);
            cursor = command_end;
            continue;
        }

        let mut arg_open = command_end;
        while arg_open < bytes.len() && bytes[arg_open].is_ascii_whitespace() {
            arg_open += 1;
        }
        if arg_open < bytes.len()
            && bytes[arg_open] == b'['
            && let Some(close) = content[arg_open + 1..].find(']')
        {
            arg_open += close + 2;
            while arg_open < bytes.len() && bytes[arg_open].is_ascii_whitespace() {
                arg_open += 1;
            }
        }
        if arg_open >= bytes.len() || bytes[arg_open] != b'{' {
            output.push_str(&content[cursor..command_end]);
            cursor = command_end;
            continue;
        }
        let arg_start = arg_open + 1;
        let Some(arg_end_relative) = content[arg_start..].find('}') else {
            output.push_str(&content[cursor..]);
            break;
        };
        let arg_end = arg_start + arg_end_relative;
        match transform(command, &content[arg_start..arg_end]) {
            ArgumentEdit::Keep => {
                output.push_str(&content[cursor..=arg_end]);
            }
            ArgumentEdit::Replace(value) => {
                output.push_str(&content[cursor..arg_start]);
                output.push_str(&value);
                output.push('}');
                changed += 1;
            }
            ArgumentEdit::Remove => {
                output.push_str(&content[cursor..start]);
                changed += 1;
            }
        }
        cursor = arg_end + 1;
    }
    (output, changed)
}

fn rewrite_latex_reference_text(content: &str, rewrites: &[ReferenceRewrite]) -> (String, usize) {
    transform_latex_path_commands(content, |command, argument| {
        if command == "bibliography" {
            return rewrite_reference_list(argument, rewrites)
                .map_or(ArgumentEdit::Keep, ArgumentEdit::Replace);
        }
        rewrite_single_reference_argument(argument, rewrites)
            .map_or(ArgumentEdit::Keep, ArgumentEdit::Replace)
    })
}

fn prune_latex_reference_text(content: &str, removed: &[RemovedReference]) -> (String, usize) {
    transform_latex_path_commands(content, |command, argument| {
        if command == "bibliography" {
            let parts: Vec<_> = argument.split(',').map(str::trim).collect();
            let kept: Vec<_> = parts
                .iter()
                .copied()
                .filter(|part| !argument_matches_removed(part, removed))
                .collect();
            if kept.len() == parts.len() {
                return ArgumentEdit::Keep;
            }
            if kept.is_empty() {
                return ArgumentEdit::Remove;
            }
            return ArgumentEdit::Replace(kept.join(", "));
        }
        if argument_matches_removed(argument, removed) {
            ArgumentEdit::Remove
        } else {
            ArgumentEdit::Keep
        }
    })
}

fn rewrite_reference_list(argument: &str, rewrites: &[ReferenceRewrite]) -> Option<String> {
    let mut changed = false;
    let parts: Vec<_> = argument
        .split(',')
        .map(|part| {
            let trimmed = part.trim();
            if let Some(updated) = rewrite_single_reference_argument(trimmed, rewrites) {
                changed = true;
                updated
            } else {
                trimmed.to_owned()
            }
        })
        .collect();
    changed.then(|| parts.join(", "))
}

fn rewrite_single_reference_argument(
    argument: &str,
    rewrites: &[ReferenceRewrite],
) -> Option<String> {
    let (normalized, had_dot_prefix) = normalize_reference_argument(argument)?;
    for rewrite in rewrites {
        let old = normalize_reference_path(&rewrite.old_path);
        let new = normalize_reference_path(&rewrite.new_path);
        let replacement = if rewrite.is_directory {
            if normalized == old {
                Some(new.clone())
            } else {
                normalized
                    .strip_prefix(&(old.clone() + "/"))
                    .map(|rest| format!("{new}/{rest}"))
            }
        } else if normalized == old {
            Some(new.clone())
        } else if Path::new(&normalized).extension().is_none() {
            let old_stem = strip_wire_extension(&old);
            (old_stem != old && normalized == old_stem).then(|| strip_wire_extension(&new))
        } else {
            None
        };
        if let Some(mut value) = replacement {
            if had_dot_prefix && !value.starts_with('/') {
                value = format!("./{value}");
            }
            return Some(value);
        }
    }
    None
}

fn argument_matches_removed(argument: &str, removed: &[RemovedReference]) -> bool {
    let Some((normalized, _)) = normalize_reference_argument(argument) else {
        return false;
    };
    removed.iter().any(|item| {
        let candidate = normalize_reference_path(&item.path);
        if normalized == candidate {
            return true;
        }
        if item.is_directory {
            return normalized
                .strip_prefix(&candidate)
                .is_some_and(|rest| rest.starts_with('/'));
        }
        let stem = strip_wire_extension(&candidate);
        stem != candidate && normalized == stem
    })
}

fn normalize_reference_argument(argument: &str) -> Option<(String, bool)> {
    let trimmed = argument.trim();
    if trimmed.is_empty() {
        return None;
    }
    let normalized = normalize_reference_path(trimmed);
    let had_dot_prefix = normalized.starts_with("./");
    let stripped = normalized.trim_start_matches("./").to_owned();
    Some((stripped, had_dot_prefix))
}

fn normalize_reference_path(path: &str) -> String {
    path.trim()
        .replace('\\', "/")
        .trim_start_matches("./")
        .to_owned()
}

fn strip_wire_extension(path: &str) -> String {
    let file_start = path.rfind('/').map_or(0, |index| index + 1);
    path[file_start..].rfind('.').map_or_else(
        || path.to_owned(),
        |index| path[..file_start + index].to_owned(),
    )
}

fn read_file_tree(directory: &Path, relative: &Path) -> Result<Vec<LatexFileNode>, BridgeError> {
    let current = if relative.as_os_str().is_empty() {
        directory.to_path_buf()
    } else {
        directory.join(relative)
    };
    let entries = fs::read_dir(&current).map_err(|error| {
        BridgeError::new(
            "latex_filesystem_error",
            format!("无法读取项目目录：{error}"),
        )
    })?;
    let mut items = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if matches!(
            name.as_str(),
            ".build" | "node_modules" | "__pycache__" | "target"
        ) || name.starts_with('.')
            || (relative.as_os_str().is_empty() && name == "project.json")
        {
            continue;
        }
        let entry_relative = relative.join(&name);
        let file_type = match entry.file_type() {
            Ok(file_type) => file_type,
            Err(_) => continue,
        };
        if file_type.is_dir() {
            items.push(LatexFileNode {
                path: wire_path(&entry_relative),
                name,
                kind: "folder".into(),
                children: read_file_tree(directory, &entry_relative)?,
            });
        } else if file_type.is_file() {
            items.push(LatexFileNode {
                path: wire_path(&entry_relative),
                name,
                kind: "file".into(),
                children: Vec::new(),
            });
        }
    }
    items.sort_by(|left, right| {
        let left_rank = if left.kind == "folder" { 0 } else { 1 };
        let right_rank = if right.kind == "folder" { 0 } else { 1 };
        left_rank
            .cmp(&right_rank)
            .then_with(|| left.name.to_lowercase().cmp(&right.name.to_lowercase()))
    });
    Ok(items)
}

fn validate_project_id(project_id: &str) -> Result<(), BridgeError> {
    let valid = !project_id.is_empty()
        && project_id.len() <= 64
        && project_id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'));
    if !valid {
        return Err(BridgeError::new(
            "invalid_latex_project",
            "项目 ID 格式无效",
        ));
    }
    Ok(())
}

fn validate_project_name(name: &str) -> Result<String, BridgeError> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err(BridgeError::new(
            "invalid_latex_project",
            "项目名称不能为空",
        ));
    }
    if trimmed.chars().count() > 80 || trimmed.chars().any(char::is_control) {
        return Err(BridgeError::new(
            "invalid_latex_project",
            "项目名称无效或超过 80 个字符",
        ));
    }
    Ok(trimmed.to_owned())
}

fn safe_folder_name(name: &str) -> Result<String, BridgeError> {
    let mut sanitized: String = name
        .trim()
        .chars()
        .map(|character| {
            if character.is_control()
                || matches!(
                    character,
                    '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*'
                )
            {
                '-'
            } else {
                character
            }
        })
        .collect();
    sanitized = sanitized.trim().trim_end_matches([' ', '.']).to_owned();
    if sanitized.is_empty() || sanitized == "." || sanitized == ".." {
        return Err(BridgeError::new(
            "invalid_latex_location",
            "项目名称无法用作文件夹名称，请修改名称",
        ));
    }
    let stem = sanitized
        .split('.')
        .next()
        .unwrap_or(sanitized.as_str())
        .to_ascii_uppercase();
    if matches!(
        stem.as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    ) {
        sanitized.push_str("-project");
    }
    Ok(sanitized)
}

fn open_directory_in_file_manager(directory: &Path) -> Result<(), BridgeError> {
    #[cfg(target_os = "windows")]
    let mut command = {
        let mut command = Command::new("explorer.exe");
        command.arg(directory);
        command
    };
    #[cfg(target_os = "macos")]
    let mut command = {
        let mut command = Command::new("open");
        command.arg(directory);
        command
    };
    #[cfg(all(unix, not(target_os = "macos")))]
    let mut command = {
        let mut command = Command::new("xdg-open");
        command.arg(directory);
        command
    };
    command.spawn().map(|_| ()).map_err(|error| {
        BridgeError::new(
            "latex_open_folder_failed",
            format!("无法在文件管理器中打开项目文件夹：{error}"),
        )
    })
}

fn validate_template(template: &str) -> Result<&str, BridgeError> {
    match template {
        "zh_article" | "en_article" | "thesis" => Ok(template),
        _ => Err(BridgeError::new(
            "invalid_latex_template",
            "不支持该 LaTeX 模板",
        )),
    }
}

fn validate_user_relative_path(raw_path: &str) -> Result<PathBuf, BridgeError> {
    let normalized = raw_path.trim().replace('\\', "/");
    if normalized.is_empty() {
        return Err(BridgeError::new("invalid_latex_path", "路径不能为空"));
    }
    // Unix Path components treat Windows drive prefixes as ordinary names.
    if matches!(normalized.as_bytes(), [drive, b':', ..] if drive.is_ascii_alphabetic()) {
        return Err(BridgeError::new("invalid_latex_path", "路径不能包含盘符"));
    }
    let path = PathBuf::from(&normalized);
    let mut clean = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Normal(segment) => {
                let text = segment.to_string_lossy();
                if text.is_empty() || text == ".build" || text.starts_with('-') {
                    return Err(BridgeError::new(
                        "invalid_latex_path",
                        "路径名称无效或属于内部编译目录",
                    ));
                }
                clean.push(segment);
            }
            _ => {
                return Err(BridgeError::new(
                    "invalid_latex_path",
                    "路径必须是项目目录内的相对路径",
                ));
            }
        }
    }
    if clean
        .components()
        .next()
        .is_some_and(|component| component.as_os_str() == ".build")
    {
        return Err(BridgeError::new(
            "invalid_latex_path",
            "不允许访问内部编译目录",
        ));
    }
    if clean == Path::new("project.json") {
        return Err(BridgeError::new(
            "invalid_latex_path",
            "project.json 是项目保留元数据文件",
        ));
    }
    Ok(clean)
}

fn safe_existing_path(project_dir: &Path, relative: &Path) -> Result<PathBuf, BridgeError> {
    let root = fs::canonicalize(project_dir).map_err(|error| {
        BridgeError::new(
            "latex_filesystem_error",
            format!("无法解析项目目录：{error}"),
        )
    })?;
    let candidate = fs::canonicalize(project_dir.join(relative)).map_err(|error| {
        BridgeError::new(
            "latex_path_not_found",
            format!("文件不存在或无法访问：{error}"),
        )
    })?;
    if !candidate.starts_with(&root) {
        return Err(BridgeError::new("invalid_latex_path", "路径超出项目目录"));
    }
    Ok(candidate)
}

fn safe_new_path(project_dir: &Path, relative: &Path) -> Result<PathBuf, BridgeError> {
    let root = fs::canonicalize(project_dir).map_err(|error| {
        BridgeError::new(
            "latex_filesystem_error",
            format!("无法解析项目目录：{error}"),
        )
    })?;
    let file_name = relative
        .file_name()
        .ok_or_else(|| BridgeError::new("invalid_latex_path", "目标路径缺少文件或文件夹名称"))?;
    let parent_relative = relative.parent().unwrap_or_else(|| Path::new(""));
    let parent_candidate = project_dir.join(parent_relative);
    let parent = if parent_relative.as_os_str().is_empty() {
        root.clone()
    } else {
        fs::canonicalize(&parent_candidate).map_err(|error| {
            BridgeError::new("latex_path_not_found", format!("目标父目录不存在：{error}"))
        })?
    };
    if !parent.starts_with(&root) {
        return Err(BridgeError::new("invalid_latex_path", "路径超出项目目录"));
    }
    Ok(parent.join(file_name))
}

fn ensure_text_extension(relative: &Path) -> Result<(), BridgeError> {
    let extension = relative
        .extension()
        .and_then(|value| value.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    if TEXT_EXTENSIONS.contains(&extension.as_str()) {
        Ok(())
    } else {
        Err(BridgeError::new(
            "latex_unsupported_file",
            "仅支持编辑 .tex、.bib、.cls、.sty、.txt 或 .md 文件",
        ))
    }
}

fn initial_content_for(relative: &Path) -> &'static str {
    match relative
        .extension()
        .and_then(|value| value.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("tex") => "% 新建 LaTeX 文件\n",
        Some("bib") => "% BibTeX references\n",
        _ => "",
    }
}

fn write_file(path: &Path, bytes: &[u8]) -> Result<(), BridgeError> {
    safety::atomic(path, bytes)
}

fn wire_path(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

fn path_contains(path: &str, directory: &str) -> bool {
    path == directory
        || path
            .strip_prefix(directory)
            .is_some_and(|rest| rest.starts_with('/'))
}

fn path_to_string(path: &Path) -> Result<String, BridgeError> {
    path.to_str()
        .map(str::to_owned)
        .ok_or_else(|| BridgeError::new("invalid_latex_path", "路径不是有效的 UTF-8"))
}

fn current_preview_path(project_dir: &Path) -> Option<String> {
    let path = project_dir.join(".build").join(PREVIEW_PDF_NAME);
    if path.is_file() {
        fs::canonicalize(path)
            .ok()
            .and_then(|path| path.to_str().map(str::to_owned))
    } else {
        None
    }
}

fn stop_active_build(manager: &LatexManager, project_id: &str, build_id: &str) {
    let build = {
        let mut active = manager
            .active
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        if active
            .get(project_id)
            .is_some_and(|build| build.build_id == build_id)
        {
            active.remove(project_id)
        } else {
            None
        }
    };
    if let Some(build) = build {
        build.cancelled.store(true, Ordering::SeqCst);
        let _ = build.child.kill();
    }
}

fn finish_active_build(manager: &LatexManager, project_id: &str, build_id: &str) {
    let mut active = manager
        .active
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    if active
        .get(project_id)
        .is_some_and(|build| build.build_id == build_id)
    {
        active.remove(project_id);
    }
}

fn parse_diagnostics(lines: &[String]) -> Vec<LatexDiagnostic> {
    let mut diagnostics = Vec::new();
    for raw in lines {
        let line = raw.trim();
        let lower = line.to_ascii_lowercase();
        if lower.contains("does not contain requested") {
            continue;
        }
        if let Some(message) = line.strip_prefix("error: ") {
            push_diagnostic(
                &mut diagnostics,
                LatexDiagnostic {
                    severity: "error".into(),
                    file: None,
                    line: None,
                    message: message.to_owned(),
                },
            );
            continue;
        }
        if let Some(message) = line.strip_prefix("warning: ") {
            push_diagnostic(
                &mut diagnostics,
                LatexDiagnostic {
                    severity: "warning".into(),
                    file: None,
                    line: None,
                    message: message.to_owned(),
                },
            );
            continue;
        }
        if lower.starts_with("overfull \\") || lower.starts_with("underfull \\") {
            push_diagnostic(
                &mut diagnostics,
                LatexDiagnostic {
                    severity: "warning".into(),
                    file: None,
                    line: None,
                    message: line.to_owned(),
                },
            );
            continue;
        }
        if let Some(diagnostic) = parse_file_line_diagnostic(line) {
            push_diagnostic(&mut diagnostics, diagnostic);
            continue;
        }
        if let Some(message) = line.strip_prefix("! ") {
            push_diagnostic(
                &mut diagnostics,
                LatexDiagnostic {
                    severity: "error".into(),
                    file: None,
                    line: None,
                    message: message.to_owned(),
                },
            );
            continue;
        }
        if line.contains("LaTeX Warning:")
            || line.contains("Package ") && line.contains(" Warning:")
        {
            push_diagnostic(
                &mut diagnostics,
                LatexDiagnostic {
                    severity: "warning".into(),
                    file: None,
                    line: None,
                    message: line.to_owned(),
                },
            );
        }
    }
    diagnostics
}

fn build_diagnostics(job_dir: &Path, main_stem: &str, streamed: &[String]) -> Vec<LatexDiagnostic> {
    let log_path = job_dir.join(format!("{main_stem}.log"));
    if let Ok(bytes) = fs::read(&log_path) {
        let text = String::from_utf8_lossy(&bytes);
        let final_lines: Vec<String> = text.lines().map(str::to_owned).collect();
        return parse_diagnostics(&final_lines);
    }
    parse_diagnostics(streamed)
}

fn parse_file_line_diagnostic(line: &str) -> Option<LatexDiagnostic> {
    let (prefix, message) = line.split_once(": ")?;
    let (file, line_number) = prefix.rsplit_once(':')?;
    let line = line_number.parse::<u32>().ok()?;
    let extension = Path::new(file).extension()?.to_str()?.to_ascii_lowercase();
    if !matches!(
        extension.as_str(),
        "tex" | "sty" | "cls" | "bib" | "aux" | "toc" | "out"
    ) {
        return None;
    }
    let lower = message.to_ascii_lowercase();
    let severity = if lower.contains("warning") {
        "warning"
    } else {
        "error"
    };
    Some(LatexDiagnostic {
        severity: severity.into(),
        file: Some(file.replace('\\', "/")),
        line: Some(line),
        message: message.to_owned(),
    })
}

fn push_diagnostic(diagnostics: &mut Vec<LatexDiagnostic>, diagnostic: LatexDiagnostic) {
    if diagnostics.len() >= 200 {
        return;
    }
    if !diagnostics.iter().any(|existing| existing == &diagnostic) {
        diagnostics.push(diagnostic);
    }
}

fn with_sidecar_directory_on_path(
    command: tauri_plugin_shell::process::Command,
) -> tauri_plugin_shell::process::Command {
    let Some(executable_dir) = std::env::current_exe()
        .ok()
        .and_then(|executable| executable.parent().map(Path::to_path_buf))
    else {
        return command;
    };
    let mut paths = vec![executable_dir];
    if let Some(existing_path) = std::env::var_os("PATH") {
        paths.extend(std::env::split_paths(&existing_path));
    }
    match std::env::join_paths(paths) {
        Ok(path) => command.env("PATH", path),
        Err(_) => command,
    }
}

fn apply_network_proxy(
    command: tauri_plugin_shell::process::Command,
) -> tauri_plugin_shell::process::Command {
    let has_explicit_proxy = std::env::var_os("HTTPS_PROXY").is_some()
        || std::env::var_os("https_proxy").is_some()
        || std::env::var_os("ALL_PROXY").is_some()
        || std::env::var_os("all_proxy").is_some();
    if has_explicit_proxy {
        return command;
    }
    let Some(proxy) = system_http_proxy() else {
        return command;
    };
    command.env("HTTP_PROXY", &proxy).env("HTTPS_PROXY", &proxy)
}

#[cfg(target_os = "windows")]
fn system_http_proxy() -> Option<String> {
    use winreg::{RegKey, enums::HKEY_CURRENT_USER};
    let key = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey("Software\\Microsoft\\Windows\\CurrentVersion\\Internet Settings")
        .ok()?;
    let enabled: u32 = key.get_value("ProxyEnable").ok()?;
    if enabled == 0 {
        return None;
    }
    let raw: String = key.get_value("ProxyServer").ok()?;
    let address = if raw.contains('=') {
        raw.split(';')
            .filter_map(|entry| entry.split_once('='))
            .find(|(scheme, _)| scheme.eq_ignore_ascii_case("https"))
            .or_else(|| {
                raw.split(';')
                    .filter_map(|entry| entry.split_once('='))
                    .find(|(scheme, _)| scheme.eq_ignore_ascii_case("http"))
            })
            .map(|(_, address)| address.trim().to_owned())?
    } else {
        raw.trim().to_owned()
    };
    if address.is_empty() || address.to_ascii_lowercase().starts_with("socks") {
        return None;
    }
    if address.starts_with("http://") || address.starts_with("https://") {
        Some(address)
    } else {
        Some(format!("http://{address}"))
    }
}

#[cfg(not(target_os = "windows"))]
fn system_http_proxy() -> Option<String> {
    None
}

fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relative_paths_stay_inside_project() {
        assert_eq!(
            wire_path(&validate_user_relative_path("sections\\methods.tex").unwrap()),
            "sections/methods.tex"
        );
        assert!(validate_user_relative_path("../outside.tex").is_err());
        assert!(validate_user_relative_path("C:/outside.tex").is_err());
        assert!(validate_user_relative_path(".build/preview.pdf").is_err());
        assert!(validate_user_relative_path("/absolute.tex").is_err());
    }

    #[test]
    fn diagnostics_parse_common_tectonic_patterns() {
        let diagnostics = parse_diagnostics(&[
            "error: failed to load bundle".into(),
            "main.tex:17: Undefined control sequence.".into(),
            "Package hyperref Warning: Token not allowed.".into(),
            "Overfull \\hbox (12.0pt too wide) in paragraph".into(),
        ]);
        assert_eq!(diagnostics.len(), 4);
        assert_eq!(diagnostics[1].file.as_deref(), Some("main.tex"));
        assert_eq!(diagnostics[1].line, Some(17));
        assert_eq!(diagnostics[2].severity, "warning");
    }

    #[test]
    fn text_extensions_are_enforced() {
        assert!(ensure_text_extension(Path::new("main.tex")).is_ok());
        assert!(ensure_text_extension(Path::new("references.bib")).is_ok());
        assert!(ensure_text_extension(Path::new("figure.png")).is_err());
    }

    #[test]
    fn main_file_prefix_matching_is_path_aware() {
        assert!(path_contains("sections/methods.tex", "sections"));
        assert!(path_contains(
            "sections/methods.tex",
            "sections/methods.tex"
        ));
        assert!(!path_contains("sections2/methods.tex", "sections"));
    }

    #[test]
    fn default_project_contains_templates_and_preview_metadata() {
        let root =
            std::env::temp_dir().join(format!("scibento-latex-test-{}", Uuid::new_v4().simple()));
        fs::create_dir_all(&root).unwrap();
        let manager = LatexManager::new(&root).unwrap();
        manager.ensure_default_project().unwrap();
        let projects = manager.list_project_metas().unwrap();
        assert_eq!(projects.len(), 1);
        let project = &projects[0];
        assert_eq!(project.main_file, "main.tex");

        let payload = manager.build_project_payload(&project.id).unwrap();
        assert!(payload.pdf_path.is_none());
        assert!(payload.files.iter().any(|node| node.name == "sections"));
        assert!(payload.files.iter().any(|node| node.name == "main.tex"));
        let main =
            fs::read_to_string(manager.project_dir(&project.id).unwrap().join("main.tex")).unwrap();
        assert!(main.contains("ctexart"));

        let preview = manager
            .project_dir(&project.id)
            .unwrap()
            .join(".build")
            .join(PREVIEW_PDF_NAME);
        fs::write(&preview, b"%PDF-test").unwrap();
        let payload = manager.build_project_payload(&project.id).unwrap();
        assert!(payload.pdf_path.is_some());
        assert!(payload.last_compiled_at.is_some());

        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn final_log_diagnostics_do_not_leak_transient_stream_warnings() {
        let root =
            std::env::temp_dir().join(format!("scibento-latex-log-{}", Uuid::new_v4().simple()));
        fs::create_dir_all(&root).unwrap();
        fs::write(
            root.join("main.log"),
            "Package fontspec Warning: Font \"FandolSong-Regular\" does not contain requested\n(fontspec) Script \"CJK\".\n",
        )
        .unwrap();
        let streamed = vec![
            "LaTeX Warning: Citation `old' on page 1 undefined on input line 5.".to_owned(),
            "warning: internal consistency problem".to_owned(),
        ];
        assert!(build_diagnostics(&root, "main", &streamed).is_empty());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn completion_context_collects_labels_citations_and_assets() {
        let root = std::env::temp_dir().join(format!("scibento-latex-complete-{}", Uuid::new_v4()));
        fs::create_dir_all(&root).unwrap();
        let manager = LatexManager::new(&root).unwrap();
        let project = manager
            .create_project_internal("补全测试", "zh_article", None)
            .unwrap();
        let project_dir = manager.project_dir(&project.id).unwrap();
        let mut main = fs::read_to_string(project_dir.join("main.tex")).unwrap();
        main.push_str("\n\\label{sec:demo}\n");
        fs::write(project_dir.join("main.tex"), main).unwrap();
        fs::write(project_dir.join("figures").join("plot.png"), b"png").unwrap();

        let mut labels = Vec::new();
        let mut citations = Vec::new();
        let mut assets = Vec::new();
        collect_completion_context(
            &project_dir,
            Path::new(""),
            &mut labels,
            &mut citations,
            &mut assets,
        )
        .unwrap();
        sort_and_dedup(&mut labels);
        sort_and_dedup(&mut citations);
        sort_and_dedup(&mut assets);
        assert!(labels.contains(&"sec:demo".to_owned()));
        assert!(citations.contains(&"turing1950computing".to_owned()));
        assert_eq!(assets, vec!["figures/plot.png".to_owned()]);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn project_archive_round_trip_preserves_content_without_build_artifacts() {
        let root = std::env::temp_dir().join(format!("scibento-latex-archive-{}", Uuid::new_v4()));
        fs::create_dir_all(&root).unwrap();
        let manager = LatexManager::new(&root).unwrap();
        let project = manager
            .create_project_internal("导出测试", "zh_article", None)
            .unwrap();
        let project_dir = manager.project_dir(&project.id).unwrap();
        fs::write(
            project_dir.join("sections").join("methods.tex"),
            "\\section{Exported Methods}\n",
        )
        .unwrap();
        fs::write(project_dir.join("figures").join("chart.png"), b"png-data").unwrap();
        fs::write(
            project_dir.join(".build").join(PREVIEW_PDF_NAME),
            b"%PDF-artifact",
        )
        .unwrap();

        fs::write(project_dir.join("data.csv"), b"time,x").unwrap();
        let archive = root.join("roundtrip.texproj.zip");
        export_project_to_path(&manager, &project.id, &archive.to_string_lossy()).unwrap();
        let imported = import_project_from_archive(
            &manager,
            &archive.to_string_lossy(),
            Some("导入副本".into()),
        )
        .unwrap();
        assert_ne!(imported.id, project.id);
        assert_eq!(imported.name, "导入副本");
        let imported_dir = manager.project_dir(&imported.id).unwrap();
        assert_eq!(
            fs::read_to_string(imported_dir.join("sections").join("methods.tex")).unwrap(),
            "\\section{Exported Methods}\n"
        );
        assert_eq!(
            fs::read(imported_dir.join("figures").join("chart.png")).unwrap(),
            b"png-data"
        );
        assert_eq!(fs::read(imported_dir.join("data.csv")).unwrap(), b"time,x");
        assert!(!imported_dir.join(".build").exists());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn projects_can_be_created_in_and_opened_from_local_folders() {
        let root = std::env::temp_dir().join(format!("scibento-latex-folder-{}", Uuid::new_v4()));
        let app_data = root.join("app-data");
        let workspace = root.join("workspace");
        fs::create_dir_all(&app_data).unwrap();
        fs::create_dir_all(&workspace).unwrap();
        let manager = LatexManager::new(&app_data).unwrap();

        let created = manager
            .create_project_internal(
                "Local Paper",
                "en_article",
                Some(workspace.to_string_lossy().as_ref()),
            )
            .unwrap();
        let created_dir = workspace.join("Local Paper");
        assert!(created_dir.join("main.tex").is_file());
        assert_eq!(
            created.root_path.as_deref(),
            Some(
                path_to_string(&fs::canonicalize(&created_dir).unwrap())
                    .unwrap()
                    .as_str()
            )
        );
        assert!(
            manager
                .metadata_dir(&created.id)
                .unwrap()
                .join("project.json")
                .is_file()
        );

        let existing_dir = root.join("existing-project");
        fs::create_dir_all(existing_dir.join("sections")).unwrap();
        fs::write(existing_dir.join("main.tex"), "\\documentclass{article}").unwrap();
        fs::write(
            existing_dir.join("sections").join("intro.tex"),
            "\\section{Intro}",
        )
        .unwrap();
        let opened = manager
            .open_project_folder(existing_dir.to_string_lossy().as_ref())
            .unwrap();
        let reopened = manager
            .open_project_folder(existing_dir.to_string_lossy().as_ref())
            .unwrap();
        assert_eq!(opened.id, reopened.id);
        assert_eq!(opened.main_file, "main.tex");
        assert!(opened.root_path.is_some());

        let summary = manager.summary(opened).unwrap();
        assert!(summary.is_external);
        assert_eq!(
            summary.root_path,
            path_to_string(&fs::canonicalize(&existing_dir).unwrap()).unwrap()
        );
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn file_mutations_keep_latex_references_in_sync() {
        let root = std::env::temp_dir().join(format!("scibento-latex-refs-{}", Uuid::new_v4()));
        fs::create_dir_all(&root).unwrap();
        let manager = LatexManager::new(&root).unwrap();
        let project = manager
            .create_project_internal("引用测试", "zh_article", None)
            .unwrap();
        let project_dir = manager.project_dir(&project.id).unwrap();
        fs::write(
            project_dir.join("main.tex"),
            "\\input{sections/introduction}\n\\includegraphics[width=.5\\linewidth]{figures/plot}\n\\bibliography{references}\n",
        )
        .unwrap();
        fs::write(project_dir.join("figures").join("plot.png"), b"png").unwrap();

        fs::create_dir_all(project_dir.join("chapters")).unwrap();
        fs::rename(
            project_dir.join("sections").join("introduction.tex"),
            project_dir.join("sections").join("renamed.tex"),
        )
        .unwrap();
        rewrite_project_references(
            &project_dir,
            &[ReferenceRewrite {
                old_path: "sections/introduction.tex".into(),
                new_path: "sections/renamed.tex".into(),
                is_directory: false,
            }],
        )
        .unwrap();
        let moved = move_entries_internal(
            &manager,
            &project.id,
            vec!["sections/renamed.tex".into()],
            "chapters",
        )
        .unwrap();
        assert_eq!(moved.paths, vec!["chapters/renamed.tex"]);
        assert!(moved.updated_references >= 1);
        let main = fs::read_to_string(project_dir.join("main.tex")).unwrap();
        assert!(main.contains("\\input{chapters/renamed}"));

        let copied = copy_entries_internal(
            &manager,
            &project.id,
            vec!["chapters/renamed.tex".into()],
            "chapters",
        )
        .unwrap();
        assert_eq!(copied.paths, vec!["chapters/renamed-copy.tex"]);
        let deleted =
            delete_entries_internal(&manager, &project.id, vec!["chapters/renamed.tex".into()])
                .unwrap();
        assert_eq!(deleted.paths, vec!["chapters/renamed.tex"]);
        let main = fs::read_to_string(project_dir.join("main.tex")).unwrap();
        assert!(!main.contains("\\input{chapters/renamed}"));
        assert!(
            project_dir
                .join("chapters")
                .join("renamed-copy.tex")
                .is_file()
        );

        let protected =
            delete_entries_internal(&manager, &project.id, vec!["main.tex".into()]).unwrap_err();
        assert_eq!(protected.code, "latex_main_file_protected");

        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn reference_rewrites_cover_folders_options_and_bibliography_lists() {
        let source = "\\input{sections/intro}\n\\includegraphics[width=.5\\linewidth]{figures/plot}\n\\bibliography{references,archive/old}\n";
        let (updated, changed) = rewrite_latex_reference_text(
            source,
            &[
                ReferenceRewrite {
                    old_path: "sections".into(),
                    new_path: "chapters".into(),
                    is_directory: true,
                },
                ReferenceRewrite {
                    old_path: "figures/plot.png".into(),
                    new_path: "figures/result.png".into(),
                    is_directory: false,
                },
                ReferenceRewrite {
                    old_path: "archive/old.bib".into(),
                    new_path: "archive/new.bib".into(),
                    is_directory: false,
                },
            ],
        );
        assert_eq!(changed, 3);
        assert!(updated.contains("\\input{chapters/intro}"));
        assert!(updated.contains("{figures/result}"));
        assert!(updated.contains("\\bibliography{references, archive/new}"));

        let (pruned, removed) = prune_latex_reference_text(
            &updated,
            &[
                RemovedReference {
                    path: "chapters/intro.tex".into(),
                    is_directory: false,
                },
                RemovedReference {
                    path: "archive/new.bib".into(),
                    is_directory: false,
                },
            ],
        );
        assert_eq!(removed, 2);
        assert!(!pruned.contains("\\input{chapters/intro}"));
        assert!(pruned.contains("\\bibliography{references}"));
    }

    #[test]
    fn asset_import_reuses_duplicates_and_persists_clipboard_images() {
        let root = std::env::temp_dir().join(format!("scibento-latex-asset-{}", Uuid::new_v4()));
        fs::create_dir_all(&root).unwrap();
        let manager = LatexManager::new(&root).unwrap();
        let project = manager
            .create_project_internal("资源测试", "zh_article", None)
            .unwrap();
        let source_dir = root.join("incoming");
        fs::create_dir_all(&source_dir).unwrap();
        let png_bytes = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 1, 2, 3];
        let first_source = source_dir.join("first.png");
        let second_source = source_dir.join("second.png");
        fs::write(&first_source, png_bytes).unwrap();
        fs::write(&second_source, png_bytes).unwrap();

        let first = import_asset_source(
            &manager,
            &project.id,
            "figures",
            first_source.to_string_lossy().as_ref(),
        )
        .unwrap();
        let duplicate = import_asset_source(
            &manager,
            &project.id,
            "figures",
            second_source.to_string_lossy().as_ref(),
        )
        .unwrap();
        assert_eq!(first, "figures/first.png");
        assert_eq!(duplicate, first);

        let clipboard_bytes = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 9, 8, 7];
        let pasted = save_asset_bytes_internal(
            &manager,
            &project.id,
            "figures",
            "pasted.PNG",
            &clipboard_bytes,
        )
        .unwrap();
        assert_eq!(pasted, "figures/pasted.png");
        assert_eq!(
            save_asset_bytes_internal(
                &manager,
                &project.id,
                "figures",
                "另一种名字.png",
                &clipboard_bytes,
            )
            .unwrap(),
            pasted
        );
        let dropped_pdf = save_asset_bytes_internal(
            &manager,
            &project.id,
            "figures",
            "diagram.PDF",
            b"%PDF-1.7\n",
        )
        .unwrap();
        assert_eq!(dropped_pdf, "figures/diagram.pdf");
        assert_eq!(
            save_asset_bytes_internal(
                &manager,
                &project.id,
                "figures",
                "vector.EPS",
                b"%!PS-Adobe-3.0 EPSF-3.0\n",
            )
            .unwrap(),
            "figures/vector.eps"
        );
        let first_csv =
            save_project_file_bytes_internal(&manager, &project.id, "", "notes.csv", b"a,b\n1,2\n")
                .unwrap();
        assert_eq!(first_csv, "notes.csv");
        let second_csv =
            save_project_file_bytes_internal(&manager, &project.id, "", "notes.csv", b"a,b\n3,4\n")
                .unwrap();
        assert_eq!(second_csv, "notes-2.csv");
        assert_eq!(
            save_asset_bytes_internal(
                &manager,
                &project.id,
                "figures",
                "invalid.png",
                b"not a png",
            )
            .unwrap_err()
            .code,
            "latex_asset_invalid"
        );
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn forward_sync_parser_maps_source_lines_to_pdf_coordinates() {
        let content = r#"
SyncTeX Version:1
Input:1:/tmp/project/main.tex
Input:2:/tmp/project/sections/intro.tex
Output:pdf
Magnification:1000
Unit:1
X Offset:0
Y Offset:0
Content:
{1
h1,15:4661700,10961354:0,0,0
[2,8:1000000,2000000:0,0,0
{2
[2,10:3000000,4000000:0,0,0
"#;
        let nearest = parse_forward_sync(content, "sections/intro.tex", 9).unwrap();
        assert_eq!(nearest.page, 1);
        assert_eq!(nearest.line, 8);
        assert!((nearest.x - 15.258_789).abs() < 0.001);

        let exact = parse_forward_sync(content, "sections/intro.tex", 10).unwrap();
        assert_eq!(exact.page, 2);
        assert_eq!(exact.line, 10);
        assert!((exact.y - 61.035_156).abs() < 0.001);
    }

    #[test]
    fn reverse_sync_parser_maps_pdf_coordinates_to_source_line() {
        let content = r#"
SyncTeX Version:1
Input:1:/tmp/project/main.tex
Input:2:/tmp/project/sections/intro.tex
Output:pdf
Magnification:1000
Unit:1
X Offset:0
Y Offset:0
Content:
{1
h1,15:4661700,10961354:0,0,0
[2,8:1000000,2000000:0,0,0
{2
[2,10:3000000,4000000:0,0,0
"#;
        let located = parse_reverse_sync(content, 2, 45.776_367, 61.035_156).unwrap();
        assert_eq!(located.input_path, "/tmp/project/sections/intro.tex");
        assert_eq!(located.line, 10);
        assert!((located.x - 45.776_367).abs() < 0.001);
        assert!((located.y - 61.035_156).abs() < 0.001);
    }

    #[test]
    fn latex_edit_prompt_requires_only_replacement_content() {
        let prompt = build_latex_edit_prompt(
            "sections/intro.tex",
            10,
            12,
            "The result is good.",
            "The result is good.",
            "更严谨",
        );
        assert!(prompt.contains("只返回用于替换这些源码行的完整 LaTeX 内容"));
        assert!(prompt.contains("10-12"));
        assert!(prompt.contains("更严谨"));
        assert_eq!(
            clean_latex_edit_replacement("```latex\nThe revised text.\n```"),
            "The revised text."
        );
    }

    #[test]
    fn compile_fix_json_is_validated_and_applied_atomically() {
        let root = std::env::temp_dir().join(format!("scibento-latex-fix-{}", Uuid::new_v4()));
        fs::create_dir_all(&root).unwrap();
        let manager = LatexManager::new(&root).unwrap();
        let project = manager
            .create_project_internal("编译修复测试", "zh_article", None)
            .unwrap();
        let project_dir = manager.project_dir(&project.id).unwrap();
        fs::write(
            project_dir.join("main.tex"),
            "\\documentclass{article}\n\\begin{document}\n\\end{document}\n",
        )
        .unwrap();
        let response = "```json\n{\"summary\":\"替换文档类\",\"edits\":[{\"path\":\"main.tex\",\"startLine\":1,\"endLine\":1,\"replacement\":\"\\\\documentclass{ctexart}\"}]}\n```";
        let proposal = parse_compile_fix_response(&project_dir, response).unwrap();
        assert_eq!(proposal.summary, "替换文档类");
        assert_eq!(proposal.edits.len(), 1);
        apply_compile_fix_edits(&manager, &project.id, proposal.edits).unwrap();
        let updated = fs::read_to_string(project_dir.join("main.tex")).unwrap();
        assert!(updated.starts_with("\\documentclass{ctexart}\n"));
        assert!(updated.contains("\\end{document}"));
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn large_latex_images_are_scanned_for_developer_instructions_while_skipping_build_dir() {
        let root = std::env::temp_dir().join(format!("scibento-latex-img-{}", Uuid::new_v4()));
        fs::create_dir_all(root.join("figures")).unwrap();
        fs::create_dir_all(root.join(".build")).unwrap();
        fs::write(root.join("figures/small.png"), b"tiny").unwrap();
        let build_file = File::create(root.join(".build/huge.png")).unwrap();
        build_file.set_len(12 * 1024 * 1024).unwrap();
        assert!(build_latex_chat_developer_instructions(&root).is_none());

        let big_figure = File::create(root.join("figures/monitoring_workflow.jpg")).unwrap();
        big_figure.set_len(37 * 1024 * 1024).unwrap();
        let instructions = build_latex_chat_developer_instructions(&root).unwrap();
        assert!(instructions.contains("figures/monitoring_workflow.jpg"));
        assert!(instructions.contains("37.0 MB"));
        assert!(!instructions.contains(".build/huge.png"));
        assert!(!instructions.contains("small.png"));
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn failed_latex_chat_turn_returns_formatted_error_even_with_prior_agent_messages() {
        let outcome = crate::agent::TurnOutcome {
            thread_id: "thread-1".into(),
            turn_id: "turn-1".into(),
            status: "failed".into(),
            completed: json!({
                "threadReset": true,
                "turn": {
                    "id": "turn-1",
                    "status": "failed",
                    "items": [
                        {"type": "agentMessage", "id": "1", "text": "我会先核对流程图内容"}
                    ],
                    "error": {
                        "message": r#"{"error":{"message":"input[32].output[0]: image file size exceeds limit 32 MB","type":"invalid_request_error"}}"#
                    }
                }
            }),
        };
        let error = extract_latex_chat_answer(&outcome).unwrap_err();
        assert_eq!(error.code, "latex_chat_thread_reset");
        assert!(error.message.contains("单图大小限制"));
        assert!(error.message.contains("当前会话已自动重置"));
    }
}
