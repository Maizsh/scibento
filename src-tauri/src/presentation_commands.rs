use std::{
    fmt, fs,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
    time::{SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::{AppHandle, State};
use tauri_plugin_shell::{ShellExt, process::CommandEvent};
use tokio::time::timeout;
use uuid::Uuid;

use crate::agent::{AgentRouter, BridgeError, PermissionMode, RunTurnRequest};
use crate::translation::extract_assistant_text;

const PROJECTS_DIR_NAME: &str = "presentation_projects";
const MAX_MARKDOWN_BYTES: usize = 2 * 1024 * 1024;
const MAX_EXPORT_BYTES: usize = 100 * 1024 * 1024;
const IMPORT_TIMEOUT: Duration = Duration::from_secs(240);
const PPTX_IMPORT_SCRIPT: &str = include_str!("presentation_import.py");
const PPTX_APPLY_SCRIPT: &str = include_str!("presentation_apply.py");

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredPresentation {
    id: String,
    name: String,
    template: String,
    updated_at: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PresentationSummary {
    id: String,
    name: String,
    template: String,
    updated_at: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PresentationProject {
    id: String,
    name: String,
    template: String,
    updated_at: u64,
    slides_markdown: String,
    root_path: String,
    pptx_model: Option<Value>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PresentationCommentRequest {
    slide_index: usize,
    #[serde(default)]
    element_index: Option<usize>,
    element_label: String,
    element_text: String,
    comment: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PresentationEditRequest {
    project_id: String,
    markdown: String,
    slide_index: usize,
    comments: Vec<PresentationCommentRequest>,
    #[serde(default)]
    permission_mode: PermissionMode,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PresentationEditResult {
    markdown: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PptxCommentRequest {
    slide_index: usize,
    #[serde(default)]
    element_id: Option<String>,
    comment: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PptxEditRequest {
    project_id: String,
    comments: Vec<PptxCommentRequest>,
    #[serde(default)]
    permission_mode: PermissionMode,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[serde(deny_unknown_fields)]
pub struct PptxEdit {
    slide_index: usize,
    element_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    x: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    y: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    w: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    h: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    fill_color: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    text_color: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PptxEditProposal {
    summary: String,
    edits: Vec<PptxEdit>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PresentationError {
    pub code: String,
    pub message: String,
}

impl PresentationError {
    fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
        }
    }
}

impl fmt::Display for PresentationError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for PresentationError {}

impl From<BridgeError> for PresentationError {
    fn from(error: BridgeError) -> Self {
        Self::new(error.code, error.message)
    }
}

pub struct PresentationManager {
    projects_dir: PathBuf,
    import_script_path: PathBuf,
    apply_script_path: PathBuf,
}

impl PresentationManager {
    pub fn new(app_data_dir: &Path) -> Result<Self, PresentationError> {
        let projects_dir = app_data_dir.join(PROJECTS_DIR_NAME);
        let cache_dir = app_data_dir.join("cache").join("presentation");
        for directory in [&projects_dir, &cache_dir] {
            fs::create_dir_all(directory).map_err(|error| {
                PresentationError::new(
                    "presentation_filesystem_error",
                    format!("无法创建演示项目目录：{error}"),
                )
            })?;
        }
        let import_script_path = cache_dir.join("presentation_import.py");
        let apply_script_path = cache_dir.join("presentation_apply.py");
        fs::write(&import_script_path, PPTX_IMPORT_SCRIPT.as_bytes()).map_err(|error| {
            PresentationError::new(
                "presentation_filesystem_error",
                format!("无法准备 PPTX 导入脚本：{error}"),
            )
        })?;
        fs::write(&apply_script_path, PPTX_APPLY_SCRIPT.as_bytes()).map_err(|error| {
            PresentationError::new(
                "presentation_filesystem_error",
                format!("无法准备 PPTX 修改脚本：{error}"),
            )
        })?;
        Ok(Self {
            projects_dir,
            import_script_path,
            apply_script_path,
        })
    }

    fn project_dir(&self, project_id: &str) -> Result<PathBuf, PresentationError> {
        validate_project_id(project_id)?;
        Ok(self.projects_dir.join(project_id))
    }

    fn load_meta(&self, project_id: &str) -> Result<StoredPresentation, PresentationError> {
        let directory = self.project_dir(project_id)?;
        let bytes = fs::read(directory.join("presentation.json")).map_err(|error| {
            PresentationError::new(
                "presentation_project_error",
                format!("无法读取演示项目：{error}"),
            )
        })?;
        serde_json::from_slice(&bytes).map_err(|error| {
            PresentationError::new(
                "presentation_project_error",
                format!("演示项目元数据损坏：{error}"),
            )
        })
    }

    fn save_meta(&self, project: &mut StoredPresentation) -> Result<(), PresentationError> {
        project.updated_at = now_millis();
        let directory = self.project_dir(&project.id)?;
        fs::create_dir_all(&directory).map_err(|error| {
            PresentationError::new(
                "presentation_filesystem_error",
                format!("无法创建演示项目目录：{error}"),
            )
        })?;
        let bytes = serde_json::to_vec_pretty(project).map_err(|error| {
            PresentationError::new("presentation_meta_error", error.to_string())
        })?;
        fs::write(directory.join("presentation.json"), bytes).map_err(|error| {
            PresentationError::new(
                "presentation_filesystem_error",
                format!("无法保存演示项目：{error}"),
            )
        })
    }

    fn create_project_internal(
        &self,
        name: &str,
        template: &str,
    ) -> Result<StoredPresentation, PresentationError> {
        let name = validate_project_name(name)?;
        let template = match template {
            "poster" => "poster",
            _ => "slides",
        };
        let id = Uuid::new_v4().simple().to_string();
        let directory = self.project_dir(&id)?;
        fs::create_dir_all(directory.join("assets")).map_err(|error| {
            PresentationError::new(
                "presentation_filesystem_error",
                format!("无法创建演示项目：{error}"),
            )
        })?;
        let markdown = initial_slides_markdown(&name, template);
        fs::write(directory.join("slides.md"), markdown.as_bytes()).map_err(|error| {
            PresentationError::new(
                "presentation_filesystem_error",
                format!("无法写入 slides.md：{error}"),
            )
        })?;
        let mut project = StoredPresentation {
            id,
            name,
            template: template.to_owned(),
            updated_at: now_millis(),
        };
        self.save_meta(&mut project)?;
        Ok(project)
    }

    fn ensure_default_project(&self) -> Result<(), PresentationError> {
        if self.list_metas()?.is_empty() {
            self.create_project_internal("我的演示文稿", "slides")?;
        }
        Ok(())
    }

    fn list_metas(&self) -> Result<Vec<StoredPresentation>, PresentationError> {
        let entries = fs::read_dir(&self.projects_dir).map_err(|error| {
            PresentationError::new(
                "presentation_filesystem_error",
                format!("无法读取演示项目列表：{error}"),
            )
        })?;
        let mut projects = Vec::new();
        for entry in entries.flatten() {
            if !entry.file_type().is_ok_and(|file_type| file_type.is_dir()) {
                continue;
            }
            if let Ok(project) = read_meta(&entry.path()) {
                projects.push(project);
            }
        }
        projects.sort_by_key(|project| std::cmp::Reverse(project.updated_at));
        Ok(projects)
    }

    fn open_project(&self, project_id: &str) -> Result<PresentationProject, PresentationError> {
        let project = self.load_meta(project_id)?;
        let directory = self.project_dir(project_id)?;
        let (slides_markdown, pptx_model) = if project.template == "pptx" {
            let bytes = fs::read(directory.join("pptx-model.json")).map_err(|error| {
                PresentationError::new(
                    "presentation_project_error",
                    format!("无法读取 PPTX 元素模型：{error}"),
                )
            })?;
            let model = serde_json::from_slice::<Value>(&bytes).map_err(|error| {
                PresentationError::new(
                    "presentation_project_error",
                    format!("PPTX 元素模型损坏：{error}"),
                )
            })?;
            (String::new(), Some(model))
        } else {
            let markdown = fs::read_to_string(directory.join("slides.md")).map_err(|error| {
                PresentationError::new(
                    "presentation_project_error",
                    format!("无法读取 slides.md：{error}"),
                )
            })?;
            (markdown, None)
        };
        Ok(PresentationProject {
            id: project.id,
            name: project.name,
            template: project.template,
            updated_at: project.updated_at,
            slides_markdown,
            root_path: directory.to_string_lossy().to_string(),
            pptx_model,
        })
    }

    fn save_markdown_internal(
        &self,
        project_id: &str,
        markdown: &str,
    ) -> Result<(), PresentationError> {
        if markdown.len() > MAX_MARKDOWN_BYTES {
            return Err(PresentationError::new(
                "presentation_markdown_too_large",
                "Slidev Markdown 超过 2 MB 限制",
            ));
        }
        let directory = self.project_dir(project_id)?;
        let mut meta = self.load_meta(project_id)?;
        fs::write(directory.join("slides.md"), markdown.as_bytes()).map_err(|error| {
            PresentationError::new(
                "presentation_filesystem_error",
                format!("无法保存 slides.md：{error}"),
            )
        })?;
        self.save_meta(&mut meta)
    }
}

fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

async fn run_uv_python_pptx(
    app: &AppHandle,
    working_dir: &Path,
    script_path: &Path,
    extra_args: &[String],
) -> Result<(), PresentationError> {
    let script_arg = script_path.to_string_lossy().to_string();
    let mut args = vec![
        "run".to_owned(),
        "--quiet".to_owned(),
        "--with".to_owned(),
        "python-pptx".to_owned(),
        "python".to_owned(),
        script_arg,
    ];
    args.extend_from_slice(extra_args);
    let mut command = app
        .shell()
        .sidecar("uv")
        .map_err(|error| {
            PresentationError::new(
                "presentation_import_uv",
                format!("找不到内置 uv sidecar：{error}"),
            )
        })?
        .args(args)
        .current_dir(working_dir)
        .set_process_group(true)
        .kill_on_drop(true);
    command = command.env("PYTHONUTF8", "1");
    let (mut receiver, child) = command.spawn().map_err(|error| {
        PresentationError::new(
            "presentation_import_uv",
            format!("无法启动 UV 导入器：{error}"),
        )
    })?;
    let mut stderr = String::new();
    let mut exit_code = None;
    let received = timeout(IMPORT_TIMEOUT, async {
        while let Some(event) = receiver.recv().await {
            match event {
                CommandEvent::Stderr(bytes) => {
                    if stderr.len() < 24_000 {
                        stderr.push_str(&String::from_utf8_lossy(&bytes));
                        stderr.push('\n');
                    }
                }
                CommandEvent::Terminated(payload) => {
                    exit_code = payload.code;
                    break;
                }
                _ => {}
            }
        }
    })
    .await;
    if received.is_err() {
        let _ = child.kill();
        return Err(PresentationError::new(
            "presentation_import_timeout",
            "PPTX 处理超过 4 分钟，已自动终止",
        ));
    }
    if exit_code != Some(0) {
        let detail = stderr.trim();
        return Err(PresentationError::new(
            "presentation_import_failed",
            if detail.is_empty() {
                "PPTX 处理失败，请确认文件未损坏".to_owned()
            } else {
                format!(
                    "PPTX 处理失败：{}",
                    detail.chars().take(600).collect::<String>()
                )
            },
        ));
    }
    Ok(())
}

fn validate_project_id(project_id: &str) -> Result<(), PresentationError> {
    if project_id.is_empty()
        || project_id.len() > 64
        || !project_id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    {
        return Err(PresentationError::new(
            "invalid_presentation_project",
            "项目 ID 格式无效",
        ));
    }
    Ok(())
}

fn validate_project_name(name: &str) -> Result<String, PresentationError> {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.chars().count() > 80 || trimmed.chars().any(char::is_control) {
        return Err(PresentationError::new(
            "invalid_presentation_name",
            "项目名称不能为空、不能超过 80 个字符",
        ));
    }
    Ok(trimmed.to_owned())
}

fn read_meta(directory: &Path) -> Result<StoredPresentation, PresentationError> {
    let bytes = fs::read(directory.join("presentation.json")).map_err(|error| {
        PresentationError::new(
            "presentation_project_error",
            format!("无法读取演示项目：{error}"),
        )
    })?;
    serde_json::from_slice(&bytes).map_err(|error| {
        PresentationError::new(
            "presentation_project_error",
            format!("演示项目元数据损坏：{error}"),
        )
    })
}

fn initial_slides_markdown(name: &str, template: &str) -> String {
    let aspect_ratio = if template == "poster" { "1/1" } else { "16/9" };
    let layout = if template == "poster" {
        "center"
    } else {
        "cover"
    };
    format!(
        "---\n\
         theme: default\n\
         title: {name}\n\
         aspectRatio: {aspect_ratio}\n\
         layout: {layout}\n\
         class: text-center\n\
         ---\n\n\
         # {name}\n\n\
         在此编辑演示文稿内容\n\n\
         ---\n\
         layout: default\n\
         ---\n\n\
         ## 第二部分\n\n\
         - 点击元素添加评论\n\
         - 一键提交给 Agent 修改\n\n\
         ---\n\
         layout: center\n\
         class: text-center\n\
         ---\n\n\
         # 谢谢\n"
    )
}

fn clean_markdown_response(value: &str) -> String {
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

fn build_edit_prompt(
    _slide_index: usize,
    markdown: &str,
    comments: &[PresentationCommentRequest],
) -> String {
    let comment_text = comments
        .iter()
        .map(|comment| match comment.element_index {
            Some(element_index) => format!(
                "- 第 {} 页元素 {}「{}」：{}\n  元素内容：{}",
                comment.slide_index + 1,
                element_index + 1,
                comment.element_label,
                comment.comment.trim(),
                comment.element_text.trim()
            ),
            None => format!("- 整份演示文稿：{}", comment.comment.trim()),
        })
        .collect::<Vec<_>>()
        .join("\n");
    format!(
        "你是 SciBento 的 Slidev 编辑助手。请根据用户对幻灯片元素提出的评论，直接修改下面的完整 Slidev Markdown。\n\
        只返回修改后的完整 slides.md，不要解释，不要返回 Markdown 代码围栏，不要删除未涉及的幻灯片，不要修改无关内容。保持合法 Slidev YAML frontmatter 与 --- 分页符。\n\n\
        评论：\n{comment_text}\n\n\
        当前 slides.md：\n{markdown}"
    )
}

fn find_pptx_element<'a>(
    model: &'a Value,
    slide_index: usize,
    element_id: &str,
) -> Option<&'a Value> {
    model
        .get("slides")?
        .as_array()?
        .get(slide_index)?
        .get("elements")?
        .as_array()?
        .iter()
        .find(|element| element.get("id").and_then(Value::as_str) == Some(element_id))
}

fn is_hex_color(value: &str) -> bool {
    let hex = value.trim().strip_prefix('#').unwrap_or(value.trim());
    hex.len() == 6 && hex.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn validate_pptx_edit_for_element(
    edit: &PptxEdit,
    element: &Value,
) -> Result<(), PresentationError> {
    let element_type = element
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if edit.text.is_some() && element_type != "text" {
        return Err(PresentationError::new(
            "pptx_edit_unsupported",
            format!("元素 {} 不是文本元素，不能修改文字", edit.element_id),
        ));
    }
    if edit.text_color.is_some() && element_type != "text" {
        return Err(PresentationError::new(
            "pptx_edit_unsupported",
            format!("元素 {} 不是文本元素，不能修改文字颜色", edit.element_id),
        ));
    }
    if edit.fill_color.is_some() && matches!(element_type, "image" | "chart") {
        return Err(PresentationError::new(
            "pptx_edit_unsupported",
            format!("元素 {} 不支持修改填充颜色", edit.element_id),
        ));
    }
    if edit.text.is_none()
        && edit.x.is_none()
        && edit.y.is_none()
        && edit.w.is_none()
        && edit.h.is_none()
        && edit.fill_color.is_none()
        && edit.text_color.is_none()
    {
        return Err(PresentationError::new(
            "pptx_edit_empty_change",
            format!("元素 {} 没有实际修改字段", edit.element_id),
        ));
    }
    for value in [edit.x, edit.y, edit.w, edit.h].into_iter().flatten() {
        if !value.is_finite() || !(0.0..=1.0).contains(&value) {
            return Err(PresentationError::new(
                "pptx_edit_invalid_position",
                "修改后的位置或尺寸超出 0-1 范围",
            ));
        }
    }
    if edit.w == Some(0.0) || edit.h == Some(0.0) {
        return Err(PresentationError::new(
            "pptx_edit_invalid_position",
            "修改后的宽高必须大于 0",
        ));
    }
    for (label, value) in [
        ("填充颜色", edit.fill_color.as_deref()),
        ("文字颜色", edit.text_color.as_deref()),
    ] {
        if let Some(value) = value
            && !is_hex_color(value)
        {
            return Err(PresentationError::new(
                "pptx_edit_invalid_color",
                format!("{label}必须是 #RRGGBB 格式"),
            ));
        }
    }
    Ok(())
}

fn build_pptx_edit_input(
    model: &Value,
    comments: &[PptxCommentRequest],
) -> Result<String, PresentationError> {
    let mut targets = Vec::with_capacity(comments.len());
    let mut has_unbound_comment = false;
    for comment in comments {
        if let Some(element_id) = comment.element_id.as_deref() {
            let element =
                find_pptx_element(model, comment.slide_index, element_id).ok_or_else(|| {
                    PresentationError::new(
                        "pptx_element_not_found",
                        format!("找不到元素：{element_id}"),
                    )
                })?;
            targets.push(serde_json::json!({
                "slideIndex": comment.slide_index,
                "element": element,
                "comment": comment.comment,
            }));
        } else {
            has_unbound_comment = true;
            targets.push(serde_json::json!({
                "comment": comment.comment,
            }));
        }
    }
    let input = if has_unbound_comment {
        serde_json::json!({
            "presentation": model,
            "comments": targets,
        })
    } else {
        serde_json::json!({ "comments": targets })
    };
    serde_json::to_string(&input).map_err(|error| {
        PresentationError::new(
            "pptx_edit_input_invalid",
            format!("无法序列化 PPTX 评论：{error}"),
        )
    })
}

fn pptx_edit_schema() -> Value {
    serde_json::json!({
        "type": "object",
        "properties": {
            "summary": {"type": "string"},
            "edits": {
                "type": "array",
                "items": {
                    "type": "object",
                    "properties": {
                        "slideIndex": {"type": "integer"},
                        "elementId": {"type": "string"},
                        "text": {"type": "string"},
                        "x": {"type": "number"},
                        "y": {"type": "number"},
                        "w": {"type": "number"},
                        "h": {"type": "number"},
                        "fillColor": {"type": "string"},
                        "textColor": {"type": "string"}
                    },
                    "required": ["slideIndex", "elementId"],
                    "additionalProperties": false
                }
            }
        },
        "required": ["summary", "edits"],
        "additionalProperties": false
    })
}

fn parse_pptx_edit_response(
    model: &Value,
    response: &str,
    allow_empty_edits: bool,
) -> Result<PptxEditProposal, PresentationError> {
    let cleaned = clean_markdown_response(response);
    let start = cleaned
        .find('{')
        .ok_or_else(|| PresentationError::new("pptx_edit_invalid", "Agent 没有返回有效 JSON"))?;
    let end = cleaned
        .rfind('}')
        .ok_or_else(|| PresentationError::new("pptx_edit_invalid", "Agent 返回的 JSON 不完整"))?;
    if end < start {
        return Err(PresentationError::new(
            "pptx_edit_invalid",
            "Agent 返回的 JSON 不完整",
        ));
    }
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct RawProposal {
        #[serde(default)]
        summary: String,
        edits: Vec<PptxEdit>,
    }
    let raw: RawProposal = serde_json::from_str(&cleaned[start..=end]).map_err(|error| {
        PresentationError::new("pptx_edit_invalid", format!("无法解析修改方案：{error}"))
    })?;
    if raw.edits.len() > 50 || (raw.edits.is_empty() && !allow_empty_edits) {
        return Err(PresentationError::new(
            "pptx_edit_empty",
            "Agent 没有返回有效的 PPTX 修改",
        ));
    }
    if raw.edits.is_empty() {
        return Ok(PptxEditProposal {
            summary: if raw.summary.trim().is_empty() {
                "Agent 已回复".to_owned()
            } else {
                raw.summary.trim().to_owned()
            },
            edits: Vec::new(),
        });
    }
    for edit in &raw.edits {
        let element =
            find_pptx_element(model, edit.slide_index, &edit.element_id).ok_or_else(|| {
                PresentationError::new(
                    "pptx_edit_element_missing",
                    format!("修改方案引用了不存在的元素：{}", edit.element_id),
                )
            })?;
        validate_pptx_edit_for_element(edit, element)?;
    }
    Ok(PptxEditProposal {
        summary: if raw.summary.trim().is_empty() {
            "Agent 已生成 PPTX 修改".to_owned()
        } else {
            raw.summary.trim().to_owned()
        },
        edits: raw.edits,
    })
}

#[tauri::command]
pub fn list_presentation_projects(
    manager: State<'_, Arc<PresentationManager>>,
) -> Result<Vec<PresentationSummary>, PresentationError> {
    manager.ensure_default_project()?;
    Ok(manager
        .list_metas()?
        .into_iter()
        .map(|project| PresentationSummary {
            id: project.id,
            name: project.name,
            template: project.template,
            updated_at: project.updated_at,
        })
        .collect())
}

#[tauri::command]
pub fn create_presentation_project(
    manager: State<'_, Arc<PresentationManager>>,
    name: String,
    template: String,
) -> Result<PresentationSummary, PresentationError> {
    let project = manager.create_project_internal(&name, &template)?;
    Ok(PresentationSummary {
        id: project.id,
        name: project.name,
        template: project.template,
        updated_at: project.updated_at,
    })
}

#[tauri::command]
pub async fn import_presentation_pptx(
    app: AppHandle,
    manager: State<'_, Arc<PresentationManager>>,
    source_path: String,
) -> Result<PresentationSummary, PresentationError> {
    let source = fs::canonicalize(source_path.trim()).map_err(|error| {
        PresentationError::new(
            "presentation_import_source",
            format!("无法打开 PPTX 文件：{error}"),
        )
    })?;
    if !source.is_file()
        || source
            .extension()
            .and_then(|value| value.to_str())
            .is_none_or(|extension| !extension.eq_ignore_ascii_case("pptx"))
    {
        return Err(PresentationError::new(
            "presentation_import_source",
            "请选择 .pptx 格式的演示文稿",
        ));
    }
    let fallback_name = source
        .file_stem()
        .and_then(|value| value.to_str())
        .unwrap_or("导入的演示文稿");
    let fallback_name = validate_project_name(fallback_name)?;
    let id = Uuid::new_v4().simple().to_string();
    let directory = manager.project_dir(&id)?;
    fs::create_dir_all(directory.join("assets")).map_err(|error| {
        PresentationError::new(
            "presentation_filesystem_error",
            format!("无法创建导入项目：{error}"),
        )
    })?;

    let stored_source = directory.join("source.pptx");
    if let Err(error) = fs::copy(&source, &stored_source) {
        let _ = fs::remove_dir_all(&directory);
        return Err(PresentationError::new(
            "presentation_filesystem_error",
            format!("无法复制 PPTX 到项目目录：{error}"),
        ));
    }
    let args = vec![
        stored_source.to_string_lossy().to_string(),
        directory.to_string_lossy().to_string(),
    ];
    if let Err(error) =
        run_uv_python_pptx(&app, &directory, &manager.import_script_path, &args).await
    {
        let _ = fs::remove_dir_all(&directory);
        return Err(error);
    }

    #[derive(Deserialize)]
    struct ImportResult {
        #[serde(default)]
        title: String,
    }
    let result = fs::read_to_string(directory.join("import-result.json"))
        .ok()
        .and_then(|content| serde_json::from_str::<ImportResult>(&content).ok())
        .unwrap_or(ImportResult {
            title: fallback_name.clone(),
        });
    let name = validate_project_name(&result.title).unwrap_or(fallback_name);
    let template = "pptx";
    let mut project = StoredPresentation {
        id,
        name,
        template: template.to_owned(),
        updated_at: now_millis(),
    };
    if let Err(error) = manager.save_meta(&mut project) {
        let _ = fs::remove_dir_all(&directory);
        return Err(error);
    }
    let _ = fs::remove_file(directory.join("import-result.json"));
    Ok(PresentationSummary {
        id: project.id,
        name: project.name,
        template: project.template,
        updated_at: project.updated_at,
    })
}

#[tauri::command]
pub fn open_presentation_project(
    manager: State<'_, Arc<PresentationManager>>,
    project_id: String,
) -> Result<PresentationProject, PresentationError> {
    manager.open_project(&project_id)
}

#[tauri::command]
pub fn save_presentation_markdown(
    manager: State<'_, Arc<PresentationManager>>,
    project_id: String,
    markdown: String,
) -> Result<u64, PresentationError> {
    manager.save_markdown_internal(&project_id, &markdown)?;
    Ok(manager.load_meta(&project_id)?.updated_at)
}

#[tauri::command]
pub async fn propose_presentation_edit(
    bridge: State<'_, Arc<AgentRouter>>,
    manager: State<'_, Arc<PresentationManager>>,
    request: PresentationEditRequest,
) -> Result<PresentationEditResult, PresentationError> {
    if request.comments.is_empty() {
        return Err(PresentationError::new(
            "presentation_comments_empty",
            "请先为幻灯片元素添加评论",
        ));
    }
    if request.comments.len() > 50 {
        return Err(PresentationError::new(
            "presentation_comments_too_many",
            "一次最多提交 50 条评论",
        ));
    }
    if request
        .comments
        .iter()
        .any(|comment| comment.comment.trim().is_empty())
    {
        return Err(PresentationError::new(
            "presentation_comment_empty",
            "评论内容不能为空",
        ));
    }
    manager.save_markdown_internal(&request.project_id, &request.markdown)?;
    let directory = manager.project_dir(&request.project_id)?;
    let project_path = directory.to_string_lossy().to_string();
    let workspace_id = format!(
        "presentation-edit-{}",
        &request.project_id[..request.project_id.len().min(36)]
    );
    let prompt = build_edit_prompt(request.slide_index, &request.markdown, &request.comments);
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
    let markdown = extract_assistant_text(&outcome)
        .map(|value| clean_markdown_response(&value))
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| {
            let detail = outcome
                .completed
                .pointer("/turn/error/message")
                .and_then(serde_json::Value::as_str)
                .filter(|value| !value.trim().is_empty())
                .unwrap_or("Agent 没有返回修改后的 Slidev Markdown");
            PresentationError::new("presentation_edit_empty", detail)
        })?;
    Ok(PresentationEditResult { markdown })
}

#[tauri::command]
pub async fn propose_pptx_edit(
    bridge: State<'_, Arc<AgentRouter>>,
    manager: State<'_, Arc<PresentationManager>>,
    request: PptxEditRequest,
) -> Result<PptxEditProposal, PresentationError> {
    if request.comments.is_empty() || request.comments.len() > 50 {
        return Err(PresentationError::new(
            "pptx_comments_invalid",
            "请提交 1 到 50 条有效评论",
        ));
    }
    if request
        .comments
        .iter()
        .any(|comment| comment.comment.trim().is_empty())
    {
        return Err(PresentationError::new(
            "pptx_comment_empty",
            "评论内容不能为空",
        ));
    }
    let directory = manager.project_dir(&request.project_id)?;
    let model_bytes = fs::read(directory.join("pptx-model.json")).map_err(|error| {
        PresentationError::new(
            "pptx_model_missing",
            format!("无法读取 PPTX 元素模型：{error}"),
        )
    })?;
    let model: Value = serde_json::from_slice(&model_bytes).map_err(|error| {
        PresentationError::new("pptx_model_invalid", format!("PPTX 元素模型损坏：{error}"))
    })?;
    let prompt = build_pptx_edit_input(&model, &request.comments)?;
    let allow_empty_edits = request
        .comments
        .iter()
        .any(|comment| comment.element_id.is_none());
    let workspace_id = format!(
        "presentation-pptx-edit-{}",
        &request.project_id[..request.project_id.len().min(32)]
    );
    let outcome = bridge
        .inner()
        .run_turn(RunTurnRequest {
            control: None,
            thread_id: None,
            workspace_id: Some(workspace_id),
            project_path: Some(directory.to_string_lossy().to_string()),
            prompt,
            local_images: Vec::new(),
            output_schema: Some(pptx_edit_schema()),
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
                .filter(|value| !value.trim().is_empty())
                .unwrap_or("Agent 没有返回 PPTX 修改方案");
            PresentationError::new("pptx_edit_empty", detail)
        })?;
    parse_pptx_edit_response(&model, &response, allow_empty_edits)
}

#[tauri::command]
pub async fn apply_pptx_edits(
    app: AppHandle,
    manager: State<'_, Arc<PresentationManager>>,
    project_id: String,
    edits: Vec<PptxEdit>,
) -> Result<PresentationProject, PresentationError> {
    if edits.is_empty() || edits.len() > 50 {
        return Err(PresentationError::new(
            "pptx_edit_empty",
            "没有可应用的 PPTX 修改",
        ));
    }
    let directory = manager.project_dir(&project_id)?;
    let source_path = directory.join("source.pptx");
    let model_path = directory.join("pptx-model.json");
    let model: Value = serde_json::from_slice(
        &fs::read(&model_path)
            .map_err(|error| PresentationError::new("pptx_model_missing", error.to_string()))?,
    )
    .map_err(|error| PresentationError::new("pptx_model_invalid", error.to_string()))?;
    for edit in &edits {
        let element =
            find_pptx_element(&model, edit.slide_index, &edit.element_id).ok_or_else(|| {
                PresentationError::new(
                    "pptx_element_not_found",
                    format!("找不到元素：{}", edit.element_id),
                )
            })?;
        validate_pptx_edit_for_element(edit, element)?;
    }
    let edits_path = directory.join(format!(".edits-{}.json", Uuid::new_v4().simple()));
    let edits_bytes = serde_json::to_vec_pretty(&edits)
        .map_err(|error| PresentationError::new("pptx_edit_invalid", error.to_string()))?;
    fs::write(&edits_path, edits_bytes).map_err(|error| {
        PresentationError::new("presentation_filesystem_error", error.to_string())
    })?;
    let backup_path = directory.join(format!(".backup-{}.pptx", Uuid::new_v4().simple()));
    if let Err(error) = fs::copy(&source_path, &backup_path) {
        let _ = fs::remove_file(&edits_path);
        return Err(PresentationError::new(
            "presentation_filesystem_error",
            format!("无法备份 PPTX：{error}"),
        ));
    }
    let apply_args = vec![
        source_path.to_string_lossy().to_string(),
        model_path.to_string_lossy().to_string(),
        edits_path.to_string_lossy().to_string(),
    ];
    let apply_result =
        run_uv_python_pptx(&app, &directory, &manager.apply_script_path, &apply_args).await;
    let _ = fs::remove_file(&edits_path);
    if let Err(error) = apply_result {
        let _ = fs::remove_file(&backup_path);
        return Err(error);
    }
    let extract_args = vec![
        source_path.to_string_lossy().to_string(),
        directory.to_string_lossy().to_string(),
    ];
    if let Err(error) =
        run_uv_python_pptx(&app, &directory, &manager.import_script_path, &extract_args).await
    {
        let _ = fs::copy(&backup_path, &source_path);
        let _ =
            run_uv_python_pptx(&app, &directory, &manager.import_script_path, &extract_args).await;
        let _ = fs::remove_file(&backup_path);
        return Err(error);
    }
    let _ = fs::remove_file(&backup_path);
    let _ = fs::remove_file(directory.join("import-result.json"));
    let mut meta = manager.load_meta(&project_id)?;
    manager.save_meta(&mut meta)?;
    manager.open_project(&project_id)
}

#[tauri::command]
pub fn save_presentation_export(
    destination_path: String,
    bytes: Vec<u8>,
) -> Result<(), PresentationError> {
    if bytes.is_empty() || bytes.len() > MAX_EXPORT_BYTES {
        return Err(PresentationError::new(
            "presentation_export_size",
            "导出文件为空或超过 100 MB 限制",
        ));
    }
    let path = PathBuf::from(destination_path.trim());
    if path
        .extension()
        .and_then(|value| value.to_str())
        .is_none_or(|extension| !extension.eq_ignore_ascii_case("pptx"))
    {
        return Err(PresentationError::new(
            "presentation_export_extension",
            "请选择 .pptx 格式导出",
        ));
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| {
            PresentationError::new(
                "presentation_export_error",
                format!("无法创建导出目录：{error}"),
            )
        })?;
    }
    fs::write(path, bytes).map_err(|error| {
        PresentationError::new(
            "presentation_export_error",
            format!("无法写入 PPTX：{error}"),
        )
    })
}

#[tauri::command]
pub fn export_presentation_pptx_copy(
    manager: State<'_, Arc<PresentationManager>>,
    project_id: String,
    destination_path: String,
) -> Result<(), PresentationError> {
    let directory = manager.project_dir(&project_id)?;
    let source = directory.join("source.pptx");
    if !source.is_file() {
        return Err(PresentationError::new(
            "presentation_source_missing",
            "当前项目没有可导出的 source.pptx",
        ));
    }
    let destination = PathBuf::from(destination_path.trim());
    if destination
        .extension()
        .and_then(|value| value.to_str())
        .is_none_or(|extension| !extension.eq_ignore_ascii_case("pptx"))
    {
        return Err(PresentationError::new(
            "presentation_export_extension",
            "请选择 .pptx 格式导出",
        ));
    }
    if let Some(parent) = destination.parent() {
        fs::create_dir_all(parent).map_err(|error| {
            PresentationError::new(
                "presentation_export_error",
                format!("无法创建导出目录：{error}"),
            )
        })?;
    }
    fs::copy(&source, &destination).map_err(|error| {
        PresentationError::new(
            "presentation_export_error",
            format!("无法导出 PPTX：{error}"),
        )
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presentation_projects_round_trip_markdown() {
        let root =
            std::env::temp_dir().join(format!("scibento-presentation-{}", Uuid::new_v4().simple()));
        fs::create_dir_all(&root).unwrap();
        let manager = PresentationManager::new(&root).unwrap();
        manager.ensure_default_project().unwrap();
        let projects = manager.list_metas().unwrap();
        assert_eq!(projects.len(), 1);
        let project = manager.open_project(&projects[0].id).unwrap();
        assert!(project.slides_markdown.contains("layout: cover"));
        let updated = "---\ntheme: default\n---\n\n# 修改后\n";
        manager
            .save_markdown_internal(&project.id, updated)
            .unwrap();
        assert_eq!(
            manager.open_project(&project.id).unwrap().slides_markdown,
            updated
        );
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn edit_prompt_contains_comments_and_full_markdown() {
        let prompt = build_edit_prompt(
            1,
            "# Slide\n\n- Point",
            &[PresentationCommentRequest {
                slide_index: 1,
                element_index: Some(0),
                element_label: "h2".into(),
                element_text: "Methods".into(),
                comment: "改得更简洁".into(),
            }],
        );
        assert!(prompt.contains("第 2 页"));
        assert!(prompt.contains("改得更简洁"));
        assert!(prompt.contains("# Slide"));
    }

    #[test]
    fn pptx_edit_response_accepts_text_changes_and_validates_fields() {
        let model = serde_json::json!({
            "slides": [{
                "elements": [{
                    "id": "slide-1-shape-2",
                    "type": "text"
                }, {
                    "id": "slide-1-shape-3",
                    "type": "image"
                }]
            }]
        });
        let valid = parse_pptx_edit_response(
            &model,
            r##"{"summary":"改标题","edits":[{"slideIndex":0,"elementId":"slide-1-shape-2","text":"新标题","textColor":"#112233"}]}"##,
            false,
        )
        .unwrap();
        assert_eq!(valid.edits.len(), 1);
        assert_eq!(valid.edits[0].text.as_deref(), Some("新标题"));

        let unsupported = parse_pptx_edit_response(
            &model,
            r#"{"summary":"改图片","edits":[{"slideIndex":0,"elementId":"slide-1-shape-3","text":"不能写入图片"}]}"#,
            false,
        )
        .unwrap_err();
        assert_eq!(unsupported.code, "pptx_edit_unsupported");

        let invalid_color = parse_pptx_edit_response(
            &model,
            r#"{"summary":"改颜色","edits":[{"slideIndex":0,"elementId":"slide-1-shape-2","textColor":"red"}]}"#,
            false,
        )
        .unwrap_err();
        assert_eq!(invalid_color.code, "pptx_edit_invalid_color");

        let reply_only = parse_pptx_edit_response(
            &model,
            r#"{"summary":"当前演示文稿共 1 页","edits":[]}"#,
            true,
        )
        .unwrap();
        assert!(reply_only.edits.is_empty());
        assert_eq!(reply_only.summary, "当前演示文稿共 1 页");
    }

    #[test]
    fn pptx_edit_input_contains_only_element_context_and_raw_comment() {
        let model = serde_json::json!({
            "slides": [{
                "elements": [{
                    "id": "slide-1-shape-2",
                    "type": "text",
                    "text": "原标题"
                }]
            }]
        });
        let input = build_pptx_edit_input(
            &model,
            &[PptxCommentRequest {
                slide_index: 0,
                element_id: Some("slide-1-shape-2".into()),
                comment: "把标题改成更短的说法".into(),
            }],
        )
        .unwrap();
        let payload: Value = serde_json::from_str(&input).unwrap();
        assert_eq!(
            payload
                .pointer("/comments/0/comment")
                .and_then(Value::as_str),
            Some("把标题改成更短的说法")
        );
        assert_eq!(
            payload
                .pointer("/comments/0/element/text")
                .and_then(Value::as_str),
            Some("原标题")
        );
        assert!(!input.contains("助手"));
        assert!(!input.contains("只返回"));
        assert!(!input.contains("优先"));

        let unbound = build_pptx_edit_input(
            &model,
            &[PptxCommentRequest {
                slide_index: 0,
                element_id: None,
                comment: "整体改得更简洁".into(),
            }],
        )
        .unwrap();
        let unbound_payload: Value = serde_json::from_str(&unbound).unwrap();
        assert!(unbound_payload.get("presentation").is_some());
        assert!(unbound_payload.pointer("/comments/0/element").is_none());
        assert_eq!(
            unbound_payload
                .pointer("/comments/0/comment")
                .and_then(Value::as_str),
            Some("整体改得更简洁")
        );
    }
}
