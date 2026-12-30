use super::BridgeError;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};
use tokio::sync::{mpsc, oneshot};

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum ApprovalPolicy {
    Manual,
    AutoReview,
    Never,
    OnRequest,
    Untrusted,
    Granular {
        sandbox_approval: bool,
        rules: bool,
        mcp_elicitations: bool,
        request_permissions: bool,
        skill_approval: bool,
    },
}

impl ApprovalPolicy {
    pub fn resolve(self, mode: super::PermissionMode) -> (super::PermissionMode, Self) {
        use super::PermissionMode::DangerFullAccess;
        if self == Self::Manual {
            (super::PermissionMode::ReadOnly, self)
        } else if self == Self::AutoReview {
            (super::PermissionMode::Workspace, self)
        } else if self == Self::Never || mode == DangerFullAccess {
            (DangerFullAccess, Self::Never)
        } else {
            (mode, self)
        }
    }
}

type Reply = oneshot::Sender<Result<(), BridgeError>>;
#[derive(Clone, Debug)]
pub struct TurnControl {
    pub policy: ApprovalPolicy,
    stops: Arc<tokio::sync::Mutex<mpsc::Receiver<Reply>>>,
}
impl TurnControl {
    pub async fn next(&self) -> Option<Reply> {
        self.stops.lock().await.recv().await
    }
    pub async fn stop_before_start(&self) -> bool {
        if let Ok(reply) = self.stops.lock().await.try_recv() {
            let _ = reply.send(Ok(()));
            return true;
        }
        false
    }
}

// An operation ID belongs to one invocation, even if a session is reused.
#[derive(Default)]
pub struct RunningTurns(Mutex<HashMap<String, mpsc::Sender<Reply>>>);
pub struct Registration<'a>(&'a RunningTurns, String);
impl Drop for Registration<'_> {
    fn drop(&mut self) {
        self.0.0.lock().unwrap().remove(&self.1);
    }
}
impl RunningTurns {
    pub fn register(
        &self,
        id: String,
        policy: ApprovalPolicy,
    ) -> Result<(Registration<'_>, TurnControl), BridgeError> {
        let (tx, rx) = mpsc::channel(1);
        let mut turns = self.0.lock().unwrap();
        if turns.contains_key(&id) {
            return Err(BridgeError::new("already_running", "任务已在运行"));
        }
        turns.insert(id.clone(), tx);
        Ok((
            Registration(self, id),
            TurnControl {
                policy,
                stops: Arc::new(tokio::sync::Mutex::new(rx)),
            },
        ))
    }
    pub async fn stop(&self, id: &str) -> Result<(), BridgeError> {
        let Some(control) = self.0.lock().unwrap().get(id).cloned() else {
            return Err(BridgeError::new("not_running", "任务已结束或尚未启动"));
        };
        let (tx, rx) = oneshot::channel();
        control
            .try_send(tx)
            .map_err(|_| BridgeError::new("stop_pending", "停止请求已提交或任务已结束"))?;
        rx.await.unwrap_or(Ok(()))
    }
}

#[cfg(test)]
mod tests {
    use super::ApprovalPolicy;
    use crate::agent::PermissionMode::*;

    #[test]
    fn never_enables_full_access_only_for_the_requested_turn() {
        let policy: ApprovalPolicy = serde_json::from_str(r#""never""#).unwrap();
        assert_eq!(
            policy.resolve(Workspace),
            (DangerFullAccess, ApprovalPolicy::Never)
        );
        assert_eq!(
            ApprovalPolicy::OnRequest.resolve(Workspace),
            (Workspace, ApprovalPolicy::OnRequest)
        );
        assert_eq!(
            ApprovalPolicy::Untrusted.resolve(ReadOnly),
            (ReadOnly, ApprovalPolicy::Untrusted)
        );
    }
}
