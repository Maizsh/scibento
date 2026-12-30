use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{fmt, path::PathBuf};

#[derive(Debug, Clone, Serialize)]
pub struct BridgeError {
    pub code: String,
    pub message: String,
}

impl BridgeError {
    pub(crate) fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
        }
    }
}

impl fmt::Display for BridgeError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for BridgeError {}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunTurnRequest {
    #[serde(skip)]
    pub control: Option<super::TurnControl>,
    #[serde(default)]
    pub thread_id: Option<String>,
    #[serde(default)]
    pub workspace_id: Option<String>,
    #[serde(default)]
    pub project_path: Option<String>,
    pub prompt: String,
    #[serde(default)]
    pub local_images: Vec<PathBuf>,
    #[serde(default)]
    pub output_schema: Option<Value>,
    #[serde(default)]
    pub paper_context: Option<String>,
    #[serde(default)]
    pub context_file: Option<PaperContextFile>,
    #[serde(default)]
    pub developer_instructions: Option<String>,
    #[serde(default)]
    pub permission_mode: PermissionMode,
}

#[derive(Debug, Clone, Copy, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum PermissionMode {
    #[default]
    Default,
    ReadOnly,
    Workspace,
    DangerFullAccess,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PaperContextFile {
    pub name: String,
    pub content: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TurnOutcome {
    pub thread_id: String,
    pub turn_id: String,
    pub status: String,
    pub completed: Value,
}
