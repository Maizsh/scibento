use std::{fmt, sync::Arc};

use serde::{Deserialize, Serialize};
use tauri::State;

use crate::{
    agent::{AgentRouter, BridgeError, PaperContextFile, PermissionMode, RunTurnRequest},
    paper_store::{
        AnnotationRecord, NewAnnotation, PaperContext, PaperDocument, PaperError, PaperStore,
        RegisterPaperContent, SearchHit,
    },
    translation::{
        TranslateSelectionRequest, TranslationError, TranslationResult, extract_assistant_text,
        translate_selection as translate_with_provider,
    },
};

#[derive(Debug, Clone, Serialize)]
pub struct PaperCommandError {
    pub code: String,
    pub message: String,
}

impl PaperCommandError {
    fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
        }
    }
}

impl fmt::Display for PaperCommandError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for PaperCommandError {}

impl From<PaperError> for PaperCommandError {
    fn from(error: PaperError) -> Self {
        Self::new(error.code, error.message)
    }
}

impl From<BridgeError> for PaperCommandError {
    fn from(error: BridgeError) -> Self {
        Self::new(error.code, error.message)
    }
}

impl From<TranslationError> for PaperCommandError {
    fn from(error: TranslationError) -> Self {
        Self::new(error.code, error.message)
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaperQuote {
    pub page: usize,
    pub text: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PaperQuestionRequest {
    pub doc_id: String,
    pub question: String,
    #[serde(default)]
    pub thread_id: Option<String>,
    #[serde(default)]
    pub quotes: Vec<PaperQuote>,
    #[serde(default)]
    pub permission_mode: PermissionMode,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaperQuestionResponse {
    pub thread_id: String,
    pub turn_id: String,
    pub status: String,
    pub answer: String,
    pub coverage_label: String,
    pub full_text_included: bool,
}

#[tauri::command]
pub fn import_paper(
    store: State<'_, Arc<PaperStore>>,
    path: String,
) -> Result<PaperDocument, PaperCommandError> {
    store
        .import_paper(std::path::Path::new(&path))
        .map_err(Into::into)
}

#[tauri::command]
pub fn register_paper_content(
    store: State<'_, Arc<PaperStore>>,
    content: RegisterPaperContent,
) -> Result<PaperDocument, PaperCommandError> {
    store.register_content(content).map_err(Into::into)
}

#[tauri::command]
pub fn get_paper(
    store: State<'_, Arc<PaperStore>>,
    doc_id: String,
) -> Result<Option<PaperDocument>, PaperCommandError> {
    store.get_paper(&doc_id).map_err(Into::into)
}

#[tauri::command]
pub fn search_paper(
    store: State<'_, Arc<PaperStore>>,
    doc_id: String,
    query: String,
    limit: Option<usize>,
) -> Result<Vec<SearchHit>, PaperCommandError> {
    store
        .search(&doc_id, &query, limit.unwrap_or(8))
        .map_err(Into::into)
}

#[tauri::command]
pub fn get_paper_context(
    store: State<'_, Arc<PaperStore>>,
    doc_id: String,
    question: String,
) -> Result<PaperContext, PaperCommandError> {
    store.get_context(&doc_id, &question).map_err(Into::into)
}

#[tauri::command]
pub fn save_paper_annotation(
    store: State<'_, Arc<PaperStore>>,
    annotation: NewAnnotation,
) -> Result<AnnotationRecord, PaperCommandError> {
    store.save_annotation(annotation).map_err(Into::into)
}

#[tauri::command]
pub fn list_paper_annotations(
    store: State<'_, Arc<PaperStore>>,
    doc_id: String,
) -> Result<Vec<AnnotationRecord>, PaperCommandError> {
    store.list_annotations(&doc_id).map_err(Into::into)
}

#[tauri::command]
pub async fn run_paper_question(
    bridge: State<'_, Arc<AgentRouter>>,
    store: State<'_, Arc<PaperStore>>,
    request: PaperQuestionRequest,
) -> Result<PaperQuestionResponse, PaperCommandError> {
    let bridge = bridge.inner().clone();
    let store = store.inner().clone();
    let question = request.question.trim();
    if question.is_empty() {
        return Err(PaperCommandError::new("empty_question", "问题不能为空"));
    }
    let context = store.get_context(&request.doc_id, question)?;
    let existing_thread = request
        .thread_id
        .clone()
        .or(store.get_thread_id(&request.doc_id)?);
    let prompt = build_paper_question_prompt(question, &request.quotes);
    let permission_mode = request.permission_mode;

    let first_attempt = build_paper_turn_request(
        &request.doc_id,
        &context,
        existing_thread.clone(),
        prompt.clone(),
        permission_mode,
    );
    let outcome = match bridge.run_turn(first_attempt).await {
        Ok(outcome) => outcome,
        Err(error) if error.code == "thread_not_found" && existing_thread.is_some() => {
            let retry =
                build_paper_turn_request(&request.doc_id, &context, None, prompt, permission_mode);
            bridge.run_turn(retry).await?
        }
        Err(error) => return Err(error.into()),
    };
    store.set_thread_id(&request.doc_id, &outcome.thread_id)?;
    let answer = turn_answer_or_error(&outcome)?;

    Ok(PaperQuestionResponse {
        thread_id: outcome.thread_id,
        turn_id: outcome.turn_id,
        status: outcome.status,
        answer,
        coverage_label: context.coverage_label,
        full_text_included: context.full_text_included,
    })
}

#[tauri::command]
pub async fn translate_selection(
    bridge: State<'_, Arc<AgentRouter>>,
    store: State<'_, Arc<PaperStore>>,
    request: TranslateSelectionRequest,
) -> Result<TranslationResult, PaperCommandError> {
    let bridge = bridge.inner().clone();
    let store = store.inner().clone();
    translate_with_provider(&bridge, &store, request)
        .await
        .map_err(Into::into)
}

fn build_paper_turn_request(
    doc_id: &str,
    context: &PaperContext,
    thread_id: Option<String>,
    prompt: String,
    permission_mode: PermissionMode,
) -> RunTurnRequest {
    let new_thread = thread_id.is_none();
    RunTurnRequest {
        control: None,
        thread_id,
        workspace_id: new_thread.then(|| format!("paper-{}", &doc_id[..doc_id.len().min(24)])),
        project_path: None,
        prompt,
        local_images: Vec::new(),
        output_schema: None,
        paper_context: new_thread.then(|| context.context.clone()),
        context_file: new_thread.then(|| PaperContextFile {
            name: context.context_file_name.clone(),
            content: context.context_file_content.clone(),
        }),
        developer_instructions: None,
        permission_mode,
    }
}

fn build_paper_question_prompt(question: &str, quotes: &[PaperQuote]) -> String {
    let mut prompt = String::new();
    if !quotes.is_empty() {
        prompt.push_str("用户在 PDF 中选中了以下原文，请将这些位置作为重点上下文：\n");
        for quote in quotes {
            prompt.push_str(&format!("- 第 {} 页：{}\n", quote.page, quote.text.trim()));
        }
        prompt.push('\n');
    }
    prompt.push_str(question.trim());
    prompt.push_str(
        "\n\n回答要求：优先依据论文全文；引用原文或页码时使用 [第N页](#page-N) 的 Markdown 链接格式。",
    );
    prompt
}

fn turn_answer_or_error(outcome: &crate::agent::TurnOutcome) -> Result<String, PaperCommandError> {
    if let Some(answer) = extract_assistant_text(outcome) {
        return Ok(answer);
    }
    let detail = outcome
        .completed
        .pointer("/turn/error/message")
        .and_then(serde_json::Value::as_str)
        .filter(|message| !message.trim().is_empty());
    if let Some(detail) = detail {
        return Err(PaperCommandError::new("paper_turn_failed", detail));
    }
    Err(PaperCommandError::new(
        "paper_answer_empty",
        "模型没有返回可显示的答案",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paper_question_prompt_includes_quotes_and_citation_contract() {
        let prompt = build_paper_question_prompt(
            "这篇论文如何处理长距离依赖？",
            &[PaperQuote {
                page: 2,
                text: "multi-head self-attention".into(),
            }],
        );

        assert!(prompt.contains("第 2 页"));
        assert!(prompt.contains("multi-head self-attention"));
        assert!(prompt.contains("这篇论文如何处理长距离依赖？"));
        assert!(prompt.contains("[第N页](#page-N)"));
    }

    #[test]
    fn failed_turn_surfaces_model_error_message() {
        let outcome = crate::agent::TurnOutcome {
            thread_id: "thread-1".into(),
            turn_id: "turn-1".into(),
            status: "failed".into(),
            completed: serde_json::json!({
                "turn": {
                    "id": "turn-1",
                    "status": "failed",
                    "error": {"message": "Please log in to Codex"}
                }
            }),
        };

        let error = turn_answer_or_error(&outcome).unwrap_err();
        assert_eq!(error.code, "paper_turn_failed");
        assert!(error.message.contains("Please log in"));
    }
}
