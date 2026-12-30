use super::{BridgeError, RunTurnRequest, TurnOutcome, codex::CodexBridge};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    fs,
    future::Future,
    path::{Path, PathBuf},
    pin::Pin,
    sync::{Arc, Mutex},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Engine {
    Codex,
    Dsh,
}

impl Engine {
    // Preserve legacy Codex IDs. DSH must namespace all public IDs, including
    // streamed events and approval requests, before emitting them to the UI.
    fn owner(id: &str) -> Self {
        if id.starts_with("dsh:") {
            Self::Dsh
        } else {
            Self::Codex
        }
    }
}

type Reply<'a, T> = Pin<Box<dyn Future<Output = Result<T, BridgeError>> + Send + 'a>>;

trait AgentRuntime: Send + Sync {
    fn run_turn(&self, request: RunTurnRequest) -> Reply<'_, TurnOutcome>;
    fn respond_approval<'a>(&'a self, id: &'a str, approved: bool) -> Reply<'a, ()>;
    fn cleanup_blocking(&self);
}

impl AgentRuntime for CodexBridge {
    fn run_turn(&self, request: RunTurnRequest) -> Reply<'_, TurnOutcome> {
        Box::pin(CodexBridge::run_turn(self, request))
    }

    fn respond_approval<'a>(&'a self, id: &'a str, approved: bool) -> Reply<'a, ()> {
        Box::pin(CodexBridge::respond_approval(self, id, approved))
    }

    fn cleanup_blocking(&self) {
        CodexBridge::cleanup_blocking(self);
    }
}

pub struct AgentRouter {
    engines: HashMap<Engine, Arc<dyn AgentRuntime>>,
    default: Mutex<Engine>,
    preference: PathBuf,
}

#[derive(Serialize)]
pub struct RuntimeSettings {
    selected: Engine,
    options: Vec<RuntimeOption>,
}

#[derive(Serialize)]
struct RuntimeOption {
    id: Engine,
    label: &'static str,
    available: bool,
}

impl AgentRouter {
    pub fn new(dir: &Path, codex: Arc<CodexBridge>) -> Self {
        let mut engines: HashMap<Engine, Arc<dyn AgentRuntime>> = HashMap::new();
        engines.insert(Engine::Codex, codex);
        Self::from_engines(dir, engines)
    }

    fn from_engines(dir: &Path, engines: HashMap<Engine, Arc<dyn AgentRuntime>>) -> Self {
        let preference = dir.join("agent-runtime.json");
        let selected = fs::read(&preference)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Engine>(&bytes).ok())
            .filter(|id| engines.contains_key(id))
            .unwrap_or(Engine::Codex);
        Self {
            engines,
            default: Mutex::new(selected),
            preference,
        }
    }

    fn engine(&self, id: Engine) -> Result<&dyn AgentRuntime, BridgeError> {
        self.engines
            .get(&id)
            .map(Arc::as_ref)
            .ok_or_else(|| BridgeError::new("runtime_unavailable", "该 Agent 引擎尚未接入"))
    }

    fn settings(&self) -> RuntimeSettings {
        RuntimeSettings {
            selected: *self.default.lock().unwrap(),
            options: [
                (Engine::Codex, "Codex"),
                (Engine::Dsh, "DeepSeek Harness (DSH)"),
            ]
            .into_iter()
            .map(|(id, label)| RuntimeOption {
                id,
                label,
                available: self.engines.contains_key(&id),
            })
            .collect(),
        }
    }

    fn select(&self, id: Engine) -> Result<(), BridgeError> {
        self.engine(id)?;
        let mut selected = self.default.lock().unwrap();
        fs::write(&self.preference, serde_json::to_vec(&id).unwrap()).map_err(|e| {
            BridgeError::new("runtime_save_failed", format!("保存引擎设置失败：{e}"))
        })?;
        *selected = id;
        Ok(())
    }

    pub async fn run_turn(&self, request: RunTurnRequest) -> Result<TurnOutcome, BridgeError> {
        let id = request
            .thread_id
            .as_deref()
            .map(Engine::owner)
            .unwrap_or_else(|| *self.default.lock().unwrap());
        self.engine(id)?.run_turn(request).await
    }

    pub async fn respond_approval(&self, id: &str, approved: bool) -> Result<(), BridgeError> {
        self.engine(Engine::owner(id))?
            .respond_approval(id, approved)
            .await
    }

    pub fn cleanup_blocking(&self) {
        for engine in self.engines.values() {
            engine.cleanup_blocking();
        }
    }
}

#[tauri::command]
pub fn agent_runtimes(router: tauri::State<'_, Arc<AgentRouter>>) -> RuntimeSettings {
    router.settings()
}

#[tauri::command]
pub fn set_agent_runtime(
    router: tauri::State<'_, Arc<AgentRouter>>,
    id: Engine,
) -> Result<RuntimeSettings, BridgeError> {
    router.select(id)?;
    Ok(router.settings())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    struct TestRuntime(&'static str);

    impl AgentRuntime for TestRuntime {
        fn run_turn(&self, _: RunTurnRequest) -> Reply<'_, TurnOutcome> {
            Box::pin(async {
                Ok(TurnOutcome {
                    thread_id: self.0.into(),
                    turn_id: "1".into(),
                    status: "completed".into(),
                    completed: json!({}),
                })
            })
        }

        fn respond_approval<'a>(&'a self, id: &'a str, _: bool) -> Reply<'a, ()> {
            Box::pin(async move {
                assert_eq!(self.0, id);
                Ok(())
            })
        }

        fn cleanup_blocking(&self) {}
    }

    #[tokio::test]
    async fn selection_only_changes_new_threads_and_survives_restart() {
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        fs::create_dir(&dir).unwrap();
        let mut engines: HashMap<Engine, Arc<dyn AgentRuntime>> = HashMap::new();
        engines.insert(Engine::Codex, Arc::new(TestRuntime("legacy")));
        engines.insert(Engine::Dsh, Arc::new(TestRuntime("dsh:2")));
        let router = AgentRouter::from_engines(&dir, engines.clone());
        let request = |id: Option<&str>| {
            serde_json::from_value(json!({"threadId": id, "prompt": "test"})).unwrap()
        };
        assert_eq!(
            router.run_turn(request(None)).await.unwrap().thread_id,
            "legacy"
        );
        router.select(Engine::Dsh).unwrap();
        assert_eq!(
            router.run_turn(request(None)).await.unwrap().thread_id,
            "dsh:2"
        );
        assert_eq!(
            router
                .run_turn(request(Some("legacy")))
                .await
                .unwrap()
                .thread_id,
            "legacy"
        );
        router.respond_approval("legacy", true).await.unwrap();
        let restored = AgentRouter::from_engines(&dir, engines.clone());
        assert_eq!(restored.settings().selected, Engine::Dsh);
        restored.select(Engine::Codex).unwrap();
        assert_eq!(
            restored
                .run_turn(request(Some("dsh:2")))
                .await
                .unwrap()
                .thread_id,
            "dsh:2"
        );
        restored.respond_approval("dsh:2", false).await.unwrap();
        engines.remove(&Engine::Dsh);
        let single = AgentRouter::from_engines(&dir, engines);
        assert_eq!(
            single.select(Engine::Dsh).unwrap_err().code,
            "runtime_unavailable"
        );
        assert_eq!(single.settings().selected, Engine::Codex);
        assert_eq!(
            single
                .run_turn(request(Some("dsh:2")))
                .await
                .unwrap_err()
                .code,
            "runtime_unavailable"
        );
        fs::remove_dir_all(dir).unwrap();
    }
}
