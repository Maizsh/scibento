use std::fmt;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::{
    agent::{AgentRouter, PermissionMode, RunTurnRequest, TurnOutcome},
    paper_store::PaperStore,
};

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TranslateSelectionRequest {
    pub text: String,
    #[serde(default)]
    pub context: Option<String>,
    #[serde(default)]
    pub target_language: Option<String>,
    #[serde(default)]
    pub permission_mode: PermissionMode,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TranslationResult {
    pub original: String,
    pub text: String,
    pub provider: String,
    pub cached: bool,
    pub target_language: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct TranslationError {
    pub code: String,
    pub message: String,
}

impl TranslationError {
    fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
        }
    }
}

impl fmt::Display for TranslationError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for TranslationError {}

pub async fn translate_selection(
    bridge: &AgentRouter,
    store: &PaperStore,
    request: TranslateSelectionRequest,
) -> Result<TranslationResult, TranslationError> {
    let original = request.text.trim().to_owned();
    if original.is_empty() {
        return Err(TranslationError::new("empty_selection", "没有可翻译的文本"));
    }
    let context = request
        .context
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or_default();
    let target_language = request
        .target_language
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| default_target_language(&original).to_owned());
    let cache_key = translation_cache_key(&original, context, &target_language);

    if let Some(cached) = store
        .get_cached_translation(&cache_key)
        .map_err(|error| TranslationError::new(error.code, error.message))?
    {
        return Ok(TranslationResult {
            original,
            text: cached.text,
            provider: cached.provider,
            cached: true,
            target_language,
        });
    }

    if let Some(translated) = local_glossary_translation(&original) {
        store
            .put_cached_translation(&cache_key, &original, &translated, "本地学术词表")
            .map_err(|error| TranslationError::new(error.code, error.message))?;
        return Ok(TranslationResult {
            original,
            text: translated,
            provider: "本地学术词表".to_owned(),
            cached: false,
            target_language,
        });
    }

    let prompt = build_translation_prompt(&original, context, &target_language);
    let outcome = bridge
        .run_turn(RunTurnRequest {
            control: None,
            thread_id: None,
            workspace_id: Some("translation".to_owned()),
            project_path: None,
            prompt,
            local_images: Vec::new(),
            output_schema: None,
            paper_context: None,
            context_file: None,
            developer_instructions: None,
            permission_mode: request.permission_mode,
        })
        .await
        .map_err(|error| TranslationError::new(error.code, error.message))?;
    let translated = extract_assistant_text(&outcome)
        .ok_or_else(|| TranslationError::new("translation_empty", "翻译模型没有返回文本"))?;
    let provider = "Codex 上下文翻译";
    store
        .put_cached_translation(&cache_key, &original, &translated, provider)
        .map_err(|error| TranslationError::new(error.code, error.message))?;

    Ok(TranslationResult {
        original,
        text: translated,
        provider: provider.to_owned(),
        cached: false,
        target_language,
    })
}

fn local_glossary_translation(text: &str) -> Option<String> {
    let normalized = text
        .trim()
        .trim_matches(|character: char| !character.is_alphanumeric() && character != '-')
        .to_ascii_lowercase();
    let translation = match normalized.as_str() {
        "attention" => "注意力",
        "self-attention" => "自注意力",
        "self attention" => "自注意力",
        "multi-head attention" => "多头注意力",
        "multi head attention" => "多头注意力",
        "transformer" => "Transformer 模型；变换器",
        "neural network" | "neural networks" => "神经网络",
        "deep learning" => "深度学习",
        "machine learning" => "机器学习",
        "model" => "模型",
        "dataset" => "数据集",
        "training" => "训练",
        "inference" => "推理",
        "evaluation" => "评估",
        "experiment" => "实验",
        "baseline" => "基线",
        "ablation" => "消融实验",
        "embedding" => "嵌入表示",
        "token" => "词元",
        "encoder" => "编码器",
        "decoder" => "解码器",
        "gradient" => "梯度",
        "loss" | "loss function" => "损失函数",
        "accuracy" => "准确率",
        "precision" => "精确率",
        "recall" => "召回率",
        "hypothesis" => "假设",
        "sample" => "样本",
        "feature" => "特征",
        "architecture" => "架构",
        "parameter" => "参数",
        "matrix" => "矩阵",
        "vector" => "向量",
        "probability" => "概率",
        "distribution" => "分布",
        "regression" => "回归",
        "classification" => "分类",
        "clustering" => "聚类",
        "simulation" => "模拟",
        "algorithm" => "算法",
        "optimization" => "优化",
        "convolution" => "卷积",
        "normalization" => "归一化",
        "residual connection" => "残差连接",
        "benchmark" => "基准测试",
        "corpus" => "语料库",
        "annotation" => "标注",
        "statistics" => "统计",
        "correlation" => "相关性",
        "coefficient" => "系数",
        "variance" => "方差",
        "significance" | "statistical significance" => "统计显著性",
        _ => return None,
    };
    Some(translation.to_owned())
}

fn build_translation_prompt(text: &str, context: &str, target_language: &str) -> String {
    format!(
        "You are an academic translation engine. Translate the selected text into {target_language}. \
Preserve technical terminology, symbols, and citation markers. Use the surrounding paragraph only to resolve meaning. \
Return only the translation, without quotes, explanations, or Markdown.\n\n\
Surrounding paragraph:\n{context}\n\nSelected text:\n{text}"
    )
}

fn default_target_language(text: &str) -> &'static str {
    let cjk = text.chars().filter(|character| is_cjk(*character)).count();
    let latin = text
        .chars()
        .filter(|character| character.is_ascii_alphabetic())
        .count();
    if cjk > 0 && cjk * 3 >= latin {
        "English"
    } else {
        "Simplified Chinese"
    }
}

fn is_cjk(character: char) -> bool {
    matches!(
        character as u32,
        0x3400..=0x4DBF
            | 0x4E00..=0x9FFF
            | 0xF900..=0xFAFF
            | 0x20000..=0x2FA1F
    )
}

pub(crate) fn extract_assistant_text(outcome: &TurnOutcome) -> Option<String> {
    let items = outcome.completed.pointer("/turn/items")?.as_array()?;
    items.iter().rev().find_map(|item| {
        (item.get("type").and_then(serde_json::Value::as_str) == Some("agentMessage"))
            .then(|| item.get("text").and_then(serde_json::Value::as_str))
            .flatten()
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(str::to_owned)
    })
}

fn translation_cache_key(text: &str, context: &str, target_language: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(text.as_bytes());
    hasher.update([0]);
    hasher.update(context.as_bytes());
    hasher.update([0]);
    hasher.update(target_language.as_bytes());
    hex::encode(hasher.finalize())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn local_academic_glossary_handles_common_terms() {
        let translation = local_glossary_translation("Attention").unwrap();
        assert!(translation.contains("注意力"));
        assert!(local_glossary_translation("self-attention").is_some());
        assert!(local_glossary_translation("unknown composed phrase").is_none());
    }

    #[test]
    fn translation_prompt_includes_selection_context_and_target_language() {
        let prompt = build_translation_prompt(
            "sparse attention routing",
            "We evaluate sparse attention routing on three long-context benchmarks.",
            "Simplified Chinese",
        );

        assert!(prompt.contains("Simplified Chinese"));
        assert!(prompt.contains("sparse attention routing"));
        assert!(prompt.contains("three long-context benchmarks"));
        assert!(prompt.contains("Return only"));
    }

    #[test]
    fn assistant_text_is_extracted_from_completed_turn_items() {
        let outcome = crate::agent::TurnOutcome {
            thread_id: "thread-1".into(),
            turn_id: "turn-1".into(),
            status: "completed".into(),
            completed: json!({
                "threadId": "thread-1",
                "turn": {
                    "id": "turn-1",
                    "status": "completed",
                    "items": [
                        {"type": "agentMessage", "id": "1", "text": "first"},
                        {"type": "agentMessage", "id": "2", "text": "注意力机制"}
                    ]
                }
            }),
        };

        assert_eq!(
            extract_assistant_text(&outcome).as_deref(),
            Some("注意力机制")
        );
    }

    #[test]
    fn translation_cache_key_changes_with_context() {
        let first = translation_cache_key("attention", "first paragraph", "Simplified Chinese");
        let repeated = translation_cache_key("attention", "first paragraph", "Simplified Chinese");
        let different = translation_cache_key("attention", "other paragraph", "Simplified Chinese");

        assert_eq!(first, repeated);
        assert_ne!(first, different);
    }
}
