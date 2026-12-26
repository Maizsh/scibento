use std::{
    collections::{HashMap, HashSet, VecDeque},
    fmt, fs,
    path::{Component, Path, PathBuf},
    sync::{
        Arc, Mutex as StdMutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Duration,
};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_shell::{
    ShellExt,
    process::{CommandChild, CommandEvent},
};
use tokio::{
    sync::{Mutex, RwLock, broadcast, mpsc, oneshot},
    task::JoinHandle,
    time::timeout,
};
use uuid::Uuid;

pub const EVENT_PROGRESS: &str = "turn:progress";
pub const EVENT_APPROVAL_NEEDED: &str = "turn:approval_needed";
pub const EVENT_FRIENDLY_ERROR: &str = "turn:friendly_error";
pub const EVENT_DELTA: &str = "turn:delta";

const RPC_REQUEST_TIMEOUT: Duration = Duration::from_secs(60);
const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_DIAGNOSTIC_LINES: usize = 200;
const MAX_INSPECTED_SCRIPT_BYTES: u64 = 2 * 1024 * 1024;
const LEGACY_WORKSPACE_AGENTS: &str = "# SciBento research workspace\n\n\
- Keep all inputs, scripts, and generated artifacts inside this workspace.\n\
- Put final figures and exports in the `artifacts/` directory.\n\
- Use `uv run python` for Python analysis and plotting.\n\
- Ask for approval before reading or writing outside this workspace.\n";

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
    pub permission_mode: CodexPermissionMode,
}

#[derive(Debug, Clone, Copy, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum CodexPermissionMode {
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

#[derive(Debug, Clone, Serialize)]
struct ProgressPayload {
    step_text: String,
    thread_id: Option<String>,
    workspace_id: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
struct DeltaPayload {
    delta: String,
    kind: String,
    thread_id: Option<String>,
    workspace_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ApprovalNeededPayload {
    pub request_id: String,
    pub human_summary: String,
    pub thread_id: Option<String>,
    pub workspace_id: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
struct FriendlyErrorPayload {
    title: String,
    message: String,
    support_hint: String,
    thread_id: Option<String>,
    workspace_id: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
struct AuthCompletedPayload {
    success: bool,
    message: String,
}

trait EventSink: Send + Sync {
    fn emit_progress(&self, payload: ProgressPayload);
    fn emit_delta(&self, payload: DeltaPayload);
    fn emit_approval_needed(&self, payload: ApprovalNeededPayload);
    fn emit_friendly_error(&self, payload: FriendlyErrorPayload);
}

struct TauriEventSink {
    app: AppHandle,
}

impl EventSink for TauriEventSink {
    fn emit_progress(&self, payload: ProgressPayload) {
        let _ = self.app.emit(EVENT_PROGRESS, payload);
    }

    fn emit_delta(&self, payload: DeltaPayload) {
        let _ = self.app.emit(EVENT_DELTA, payload);
    }

    fn emit_approval_needed(&self, payload: ApprovalNeededPayload) {
        let _ = self.app.emit(EVENT_APPROVAL_NEEDED, payload);
    }

    fn emit_friendly_error(&self, payload: FriendlyErrorPayload) {
        let _ = self.app.emit(EVENT_FRIENDLY_ERROR, payload);
    }
}

#[derive(Debug, Clone)]
struct ThreadContext {
    id: String,
    workspace_root: PathBuf,
    workspace_id: Option<String>,
    permission_mode: CodexPermissionMode,
}

#[derive(Debug, Clone)]
struct PendingApproval {
    raw_id: Value,
    method: String,
    params: Value,
}

enum Outbound {
    Frame(String),
    Shutdown(oneshot::Sender<Result<(), String>>),
}

#[derive(Clone)]
enum ClientEvent {
    Notification { method: String, params: Value },
    Closed(BridgeError),
}

struct SidecarTasks {
    reader: JoinHandle<()>,
    writer: JoinHandle<()>,
}

struct CodexClient {
    outbound: mpsc::UnboundedSender<Outbound>,
    pending: Mutex<HashMap<u64, oneshot::Sender<Result<Value, BridgeError>>>>,
    approvals: Mutex<HashMap<String, PendingApproval>>,
    threads: RwLock<HashMap<String, ThreadContext>>,
    completed_turns: Mutex<HashMap<(String, String), Value>>,
    events: broadcast::Sender<ClientEvent>,
    diagnostics: Mutex<VecDeque<String>>,
    next_id: AtomicU64,
    closed: AtomicBool,
    intentional_shutdown: AtomicBool,
    tasks: StdMutex<Option<SidecarTasks>>,
    sink: Arc<dyn EventSink>,
}

impl CodexClient {
    fn detached(outbound: mpsc::UnboundedSender<Outbound>, sink: Arc<dyn EventSink>) -> Arc<Self> {
        let (events, _) = broadcast::channel(2048);
        Arc::new(Self {
            outbound,
            pending: Mutex::new(HashMap::new()),
            approvals: Mutex::new(HashMap::new()),
            threads: RwLock::new(HashMap::new()),
            completed_turns: Mutex::new(HashMap::new()),
            events,
            diagnostics: Mutex::new(VecDeque::new()),
            next_id: AtomicU64::new(1),
            closed: AtomicBool::new(false),
            intentional_shutdown: AtomicBool::new(false),
            tasks: StdMutex::new(None),
            sink,
        })
    }

    fn attach_tasks(&self, reader: JoinHandle<()>, writer: JoinHandle<()>) {
        *self.tasks.lock().unwrap_or_else(|error| error.into_inner()) =
            Some(SidecarTasks { reader, writer });
    }

    fn is_closed(&self) -> bool {
        self.closed.load(Ordering::SeqCst)
    }

    async fn initialize(&self) -> Result<(), BridgeError> {
        self.request(
            "initialize",
            json!({
                "clientInfo": {
                    "name": "SciBento",
                    "title": "SciBento",
                    "version": env!("CARGO_PKG_VERSION"),
                },
                "capabilities": {
                    "experimentalApi": false,
                    "requestAttestation": false,
                }
            }),
        )
        .await?;

        self.notify("initialized", None)?;
        Ok(())
    }

    async fn start_thread(
        &self,
        workspace_root: &Path,
        workspace_id: Option<String>,
        permission_mode: CodexPermissionMode,
    ) -> Result<ThreadContext, BridgeError> {
        let workspace_root = canonical_or_error(workspace_root, "workspace")?;
        let workspace_text = path_to_string(&workspace_root)?;

        let mut params = Map::new();
        params.insert("cwd".into(), Value::String(workspace_text));
        apply_thread_permission(&mut params, permission_mode);
        let response = self.request("thread/start", Value::Object(params)).await?;

        let thread_id = response
            .pointer("/thread/id")
            .and_then(Value::as_str)
            .or_else(|| response.get("threadId").and_then(Value::as_str))
            .ok_or_else(|| {
                BridgeError::new("invalid_response", "thread/start 响应中缺少 thread id")
            })?
            .to_owned();

        let response_cwd = response
            .pointer("/thread/cwd")
            .and_then(Value::as_str)
            .or_else(|| response.get("cwd").and_then(Value::as_str))
            .map(PathBuf::from);

        let resolved_root = match response_cwd {
            Some(cwd) => canonical_or_error(&cwd, "thread cwd")?,
            None => workspace_root,
        };

        let context = ThreadContext {
            id: thread_id.clone(),
            workspace_root: resolved_root,
            workspace_id,
            permission_mode,
        };
        self.threads
            .write()
            .await
            .insert(thread_id, context.clone());
        Ok(context)
    }

    async fn thread_context(&self, thread_id: &str) -> Option<ThreadContext> {
        self.threads.read().await.get(thread_id).cloned()
    }

    async fn set_thread_workspace_id(&self, thread_id: &str, workspace_id: Option<String>) {
        let Some(workspace_id) = workspace_id else {
            return;
        };
        if let Some(context) = self.threads.write().await.get_mut(thread_id) {
            context.workspace_id = Some(workspace_id);
        }
    }

    async fn set_thread_permission(&self, thread_id: &str, permission_mode: CodexPermissionMode) {
        if let Some(context) = self.threads.write().await.get_mut(thread_id) {
            context.permission_mode = permission_mode;
        }
    }

    async fn workspace_id_for_thread(&self, thread_id: Option<&str>) -> Option<String> {
        let thread_id = thread_id?;
        self.threads
            .read()
            .await
            .get(thread_id)
            .and_then(|context| context.workspace_id.clone())
    }

    async fn permission_mode_for_thread(
        &self,
        thread_id: Option<&str>,
    ) -> Option<CodexPermissionMode> {
        let thread_id = thread_id?;
        self.threads
            .read()
            .await
            .get(thread_id)
            .map(|context| context.permission_mode)
    }

    async fn run_turn(
        &self,
        thread: &ThreadContext,
        request: &RunTurnRequest,
    ) -> Result<TurnOutcome, BridgeError> {
        if request.prompt.trim().is_empty() && request.local_images.is_empty() {
            return Err(BridgeError::new(
                "invalid_request",
                "prompt 和图片不能同时为空",
            ));
        }

        let mut input = Vec::new();
        if !request.prompt.trim().is_empty() {
            let prompt_text =
                compose_user_prompt(&request.prompt, request.paper_context.as_deref());
            input.push(json!({
                "type": "text",
                "text": prompt_text,
                "text_elements": [],
            }));
        }
        if let Some(context_file) = &request.context_file {
            input.push(prepare_context_file(thread, context_file)?);
        }

        for image_path in &request.local_images {
            let absolute = if image_path.is_absolute() {
                image_path.clone()
            } else {
                thread.workspace_root.join(image_path)
            };
            let metadata = fs::metadata(&absolute).map_err(|_| {
                BridgeError::new(
                    "invalid_image",
                    format!("找不到本地图片：{}", absolute.display()),
                )
            })?;
            if !metadata.is_file() {
                return Err(BridgeError::new(
                    "invalid_image",
                    format!("本地图片不是文件：{}", absolute.display()),
                ));
            }
            input.push(json!({
                "type": "localImage",
                "path": path_to_string(&absolute)?,
            }));
        }

        let mut params = Map::new();
        params.insert("threadId".into(), Value::String(thread.id.clone()));
        params.insert("input".into(), Value::Array(input));
        if let Some(schema) = &request.output_schema {
            if !schema.is_object() {
                return Err(BridgeError::new(
                    "invalid_request",
                    "outputSchema 必须是 JSON Schema 对象",
                ));
            }
            params.insert("outputSchema".into(), schema.clone());
        }
        apply_turn_permission(&mut params, thread, request.permission_mode)?;

        // Subscribe before turn/start so a very fast completion cannot be missed.
        let mut events = self.events.subscribe();
        let response = self.request("turn/start", Value::Object(params)).await?;
        let turn_id = response
            .pointer("/turn/id")
            .and_then(Value::as_str)
            .or_else(|| response.get("turnId").and_then(Value::as_str))
            .ok_or_else(|| BridgeError::new("invalid_response", "turn/start 响应中缺少 turn id"))?
            .to_owned();

        let key = (thread.id.clone(), turn_id.clone());
        if let Some(completed) = self.completed_turns.lock().await.remove(&key) {
            return Ok(build_turn_outcome(&thread.id, &turn_id, completed));
        }

        loop {
            match events.recv().await {
                Ok(ClientEvent::Notification { method, params }) if method == "turn/completed" => {
                    if completion_matches(&params, &thread.id, &turn_id) {
                        self.completed_turns.lock().await.remove(&key);
                        return Ok(build_turn_outcome(&thread.id, &turn_id, params));
                    }
                }
                Ok(ClientEvent::Closed(error)) => return Err(error),
                Ok(ClientEvent::Notification { .. }) => {}
                Err(broadcast::error::RecvError::Lagged(_)) => {
                    if let Some(completed) = self.completed_turns.lock().await.remove(&key) {
                        return Ok(build_turn_outcome(&thread.id, &turn_id, completed));
                    }
                }
                Err(broadcast::error::RecvError::Closed) => {
                    return Err(closed_error());
                }
            }
        }
    }

    async fn respond_approval(&self, request_id: &str, approved: bool) -> Result<(), BridgeError> {
        let pending = self
            .approvals
            .lock()
            .await
            .remove(request_id)
            .ok_or_else(|| {
                BridgeError::new("approval_not_found", "该审批请求不存在，或已经处理完成")
            })?;

        let result = manual_approval_response(&pending.method, &pending.params, approved)?;
        self.send_response(pending.raw_id, result).await
    }

    async fn request(&self, method: &str, params: Value) -> Result<Value, BridgeError> {
        if self.is_closed() {
            return Err(closed_error());
        }

        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (sender, receiver) = oneshot::channel();
        self.pending.lock().await.insert(id, sender);

        let frame = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
        });
        if let Err(error) = self.send_json(&frame) {
            self.pending.lock().await.remove(&id);
            return Err(error);
        }

        match timeout(RPC_REQUEST_TIMEOUT, receiver).await {
            Ok(Ok(result)) => result,
            Ok(Err(_)) => Err(closed_error()),
            Err(_) => {
                self.pending.lock().await.remove(&id);
                Err(BridgeError::new(
                    "rpc_timeout",
                    format!(
                        "Codex 在 {} 秒内没有响应 {method}",
                        RPC_REQUEST_TIMEOUT.as_secs()
                    ),
                ))
            }
        }
    }

    fn notify(&self, method: &str, params: Option<Value>) -> Result<(), BridgeError> {
        let mut frame = Map::new();
        frame.insert("jsonrpc".into(), Value::String("2.0".into()));
        frame.insert("method".into(), Value::String(method.into()));
        if let Some(params) = params {
            frame.insert("params".into(), params);
        }
        self.send_json(&Value::Object(frame))
    }

    async fn send_response(&self, id: Value, result: Value) -> Result<(), BridgeError> {
        self.send_json(&json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": result,
        }))
    }

    async fn send_error_response(
        &self,
        id: Value,
        code: i64,
        message: &str,
    ) -> Result<(), BridgeError> {
        self.send_json(&json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": {
                "code": code,
                "message": message,
            }
        }))
    }

    fn send_json(&self, value: &Value) -> Result<(), BridgeError> {
        if self.is_closed() {
            return Err(closed_error());
        }
        let mut frame = serde_json::to_vec(value)
            .map_err(|error| BridgeError::new("encode_error", error.to_string()))?;
        frame.push(b'\n');
        let frame = String::from_utf8(frame)
            .map_err(|error| BridgeError::new("encode_error", error.to_string()))?;
        self.outbound
            .send(Outbound::Frame(frame))
            .map_err(|_| closed_error())
    }

    async fn handle_line(self: &Arc<Self>, bytes: Vec<u8>) {
        let line = match String::from_utf8(bytes) {
            Ok(line) => line,
            Err(_) => {
                self.push_diagnostic("stdout 收到非 UTF-8 数据").await;
                self.sink.emit_friendly_error(FriendlyErrorPayload {
                    title: "桥接响应异常".into(),
                    message: "Codex 返回了无法识别的数据。".into(),
                    support_hint: "可以复制诊断信息进一步排查。".into(),
                    thread_id: None,
                    workspace_id: None,
                });
                return;
            }
        };

        let line = line.trim();
        if line.is_empty() {
            return;
        }

        let message: Value = match serde_json::from_str(line) {
            Ok(message) => message,
            Err(error) => {
                self.push_diagnostic(format!("stdout 非 JSON-RPC 数据：{error}"))
                    .await;
                return;
            }
        };
        self.handle_message(message).await;
    }

    async fn handle_message(self: &Arc<Self>, message: Value) {
        let Some(object) = message.as_object() else {
            self.push_diagnostic("收到非对象 JSON-RPC 消息").await;
            return;
        };

        if let Some(method) = object.get("method").and_then(Value::as_str) {
            let params = object.get("params").cloned().unwrap_or(Value::Null);
            if let Some(id) = object.get("id").cloned() {
                self.handle_server_request(id, method, params).await;
            } else {
                self.handle_notification(method, params).await;
            }
            return;
        }

        if let Some(id) = object.get("id").and_then(Value::as_u64) {
            self.handle_response(id, object).await;
            return;
        }

        self.push_diagnostic("收到无法分类的 JSON-RPC 消息").await;
    }

    async fn handle_response(self: &Arc<Self>, id: u64, object: &Map<String, Value>) {
        let Some(sender) = self.pending.lock().await.remove(&id) else {
            self.push_diagnostic(format!("收到未知请求 id={id} 的响应"))
                .await;
            return;
        };

        if let Some(result) = object.get("result") {
            let _ = sender.send(Ok(result.clone()));
            return;
        }

        if let Some(error) = object.get("error") {
            let code = error.get("code").and_then(Value::as_i64).unwrap_or(-32603);
            let message = error
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("Codex 返回了 JSON-RPC 错误");
            let _ = sender.send(Err(BridgeError::new(
                "rpc_error",
                format!("{message}（code {code}）"),
            )));
            return;
        }

        let _ = sender.send(Err(BridgeError::new(
            "invalid_response",
            "JSON-RPC 响应缺少 result 或 error",
        )));
    }

    async fn handle_notification(self: &Arc<Self>, method: &str, params: Value) {
        if method == "turn/completed" {
            if let Some((thread_id, turn_id)) = completion_key(&params) {
                self.completed_turns
                    .lock()
                    .await
                    .insert((thread_id, turn_id), params.clone());
            }
            self.emit_turn_failure_if_needed(&params).await;
        } else if method == "item/started" {
            if let Some(step_text) = item_progress_text(&params) {
                let thread_id = params
                    .get("threadId")
                    .and_then(Value::as_str)
                    .map(str::to_owned);
                let workspace_id = self.workspace_id_for_thread(thread_id.as_deref()).await;
                self.sink.emit_progress(ProgressPayload {
                    step_text: step_text.to_owned(),
                    thread_id,
                    workspace_id,
                });
            }
        } else if method == "item/agentMessage/delta" {
            if let Some(delta) = params.get("delta").and_then(Value::as_str)
                && !delta.is_empty()
            {
                let thread_id = params
                    .get("threadId")
                    .and_then(Value::as_str)
                    .map(str::to_owned);
                let workspace_id = self.workspace_id_for_thread(thread_id.as_deref()).await;
                self.sink.emit_delta(DeltaPayload {
                    delta: delta.to_owned(),
                    kind: "assistant".to_owned(),
                    thread_id,
                    workspace_id,
                });
            }
        } else if method == "error" {
            let message = params
                .pointer("/error/message")
                .and_then(Value::as_str)
                .or_else(|| params.get("message").and_then(Value::as_str))
                .unwrap_or("Codex 报告了一个错误。");
            self.push_diagnostic(format!("Codex error notification: {message}"))
                .await;
        }

        let _ = self.events.send(ClientEvent::Notification {
            method: method.to_owned(),
            params,
        });
    }

    async fn emit_turn_failure_if_needed(&self, params: &Value) {
        let status = params
            .pointer("/turn/status")
            .and_then(Value::as_str)
            .or_else(|| params.get("status").and_then(Value::as_str));
        if !matches!(status, Some("failed" | "interrupted")) {
            return;
        }

        let detail = params
            .pointer("/turn/error/message")
            .and_then(Value::as_str)
            .unwrap_or(if status == Some("interrupted") {
                "本轮任务已中止。"
            } else {
                "Codex 未能完成本轮任务。"
            });
        let thread_id = params
            .get("threadId")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let workspace_id = self.workspace_id_for_thread(thread_id.as_deref()).await;
        self.sink.emit_friendly_error(FriendlyErrorPayload {
            title: "本轮任务未完成".into(),
            message: detail.to_owned(),
            support_hint: "可以补充说明后重新运行，或导出诊断信息。".into(),
            thread_id,
            workspace_id,
        });
    }

    async fn handle_server_request(self: &Arc<Self>, id: Value, method: &str, params: Value) {
        if is_approval_method(method) {
            let thread_id = params
                .get("threadId")
                .and_then(Value::as_str)
                .or_else(|| params.get("conversationId").and_then(Value::as_str));
            if self.permission_mode_for_thread(thread_id).await
                == Some(CodexPermissionMode::DangerFullAccess)
                && let Ok(result) = manual_approval_response(method, &params, true)
            {
                if let Err(error) = self.send_response(id, result).await {
                    self.push_diagnostic(format!("自动响应 {method} 失败：{error}"))
                        .await;
                }
                return;
            }
        }
        if let Some(result) = self.auto_approval_response(method, &params).await {
            if let Err(error) = self.send_response(id, result).await {
                self.push_diagnostic(format!("自动响应 {method} 失败：{error}"))
                    .await;
            }
            return;
        }

        if is_approval_method(method) {
            let public_id = request_id_to_string(&id);
            let summary = human_approval_summary(method, &params);
            let thread_id = params
                .get("threadId")
                .and_then(Value::as_str)
                .map(str::to_owned);
            let workspace_id = self.workspace_id_for_thread(thread_id.as_deref()).await;
            self.push_diagnostic(format!("等待审批 {method} id={public_id}"))
                .await;
            let replaced = self.approvals.lock().await.insert(
                public_id.clone(),
                PendingApproval {
                    raw_id: id,
                    method: method.to_owned(),
                    params,
                },
            );
            if replaced.is_some() {
                self.push_diagnostic(format!("审批请求 id={public_id} 发生覆盖"))
                    .await;
            }
            self.sink.emit_approval_needed(ApprovalNeededPayload {
                request_id: public_id,
                human_summary: summary,
                thread_id,
                workspace_id,
            });
            return;
        }

        self.push_diagnostic(format!("拒绝不支持的 server request：{method}"))
            .await;
        let _ = self
            .send_error_response(id, -32601, "SciBento 不支持该服务端请求")
            .await;
    }

    async fn auto_approval_response(&self, method: &str, params: &Value) -> Option<Value> {
        let thread_id = params
            .get("threadId")
            .and_then(Value::as_str)
            .or_else(|| params.get("conversationId").and_then(Value::as_str))?;
        let thread = self.thread_context(thread_id).await?;

        match method {
            "item/commandExecution/requestApproval" => {
                auto_command_approval(params, &thread).then(|| json!({ "decision": "accept" }))
            }
            "item/permissions/requestApproval" => auto_permissions_approval(params, &thread),
            "execCommandApproval" => auto_legacy_exec_approval(params, &thread)
                .then(|| json!({ "decision": "approved" })),
            _ => None,
        }
    }

    async fn handle_stderr(self: &Arc<Self>, bytes: Vec<u8>) {
        let line = String::from_utf8_lossy(&bytes).trim().to_owned();
        if !line.is_empty() {
            self.push_diagnostic(format!("stderr: {line}")).await;
        }
    }

    async fn push_diagnostic(&self, line: impl Into<String>) {
        let mut diagnostics = self.diagnostics.lock().await;
        if diagnostics.len() == MAX_DIAGNOSTIC_LINES {
            diagnostics.pop_front();
        }
        diagnostics.push_back(line.into());
    }

    async fn close_with(self: &Arc<Self>, error: BridgeError, emit_error: bool) {
        if self.closed.swap(true, Ordering::SeqCst) {
            return;
        }

        let mut pending = self.pending.lock().await;
        for (_, sender) in pending.drain() {
            let _ = sender.send(Err(error.clone()));
        }
        drop(pending);

        let _ = self.events.send(ClientEvent::Closed(error.clone()));
        if emit_error {
            self.sink.emit_friendly_error(FriendlyErrorPayload {
                title: "Codex 服务已停止".into(),
                message: error.message.clone(),
                support_hint: "重新运行任务会自动启动新的隔离会话。".into(),
                thread_id: None,
                workspace_id: None,
            });
        }
    }

    async fn shutdown(self: &Arc<Self>) {
        self.intentional_shutdown.store(true, Ordering::SeqCst);
        let (sender, receiver) = oneshot::channel();
        let sent = self.outbound.send(Outbound::Shutdown(sender)).is_ok();

        if sent {
            let _ = timeout(SHUTDOWN_TIMEOUT, receiver).await;
        }

        let tasks = self
            .tasks
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .take();
        if let Some(tasks) = tasks {
            tasks.reader.abort();
            tasks.writer.abort();
        }
        self.close_with(closed_error(), false).await;
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CodexRuntimeConfig {
    #[serde(default)]
    pub relay_base_url: String,
    #[serde(default)]
    pub relay_api_key: String,
    #[serde(default)]
    pub relay_model: String,
}

impl CodexRuntimeConfig {
    pub fn summary(&self) -> String {
        if self.relay_enabled() {
            let display_url = self
                .relay_base_url
                .split(['?', '#'])
                .next()
                .unwrap_or_default();
            let mut summary = format!("中转站 {display_url}");
            if !self.relay_model.is_empty() {
                summary.push_str(&format!("，模型 {}", self.relay_model));
            }
            summary
        } else if self.relay_model.is_empty() {
            "ChatGPT 登录".to_owned()
        } else {
            format!("ChatGPT 登录，模型 {}", self.relay_model)
        }
    }

    fn relay_enabled(&self) -> bool {
        !self.relay_base_url.is_empty() && !self.relay_api_key.is_empty()
    }
}

fn normalize_runtime_config(
    mut config: CodexRuntimeConfig,
) -> Result<CodexRuntimeConfig, BridgeError> {
    config.relay_base_url = config.relay_base_url.trim().to_owned();
    config.relay_api_key = config.relay_api_key.trim().to_owned();
    config.relay_model = config.relay_model.trim().to_owned();

    if config.relay_base_url.len() > 2048 {
        return Err(BridgeError::new(
            "invalid_relay_config",
            "中转站 Base URL 过长",
        ));
    }
    if config.relay_api_key.len() > 8192 {
        return Err(BridgeError::new(
            "invalid_relay_config",
            "中转站 API Key 过长",
        ));
    }
    if config.relay_model.len() > 128
        || config
            .relay_model
            .chars()
            .any(|character| character.is_control())
    {
        return Err(BridgeError::new("invalid_relay_config", "默认模型名称无效"));
    }

    let has_base_url = !config.relay_base_url.is_empty();
    let has_api_key = !config.relay_api_key.is_empty();
    if has_base_url != has_api_key {
        return Err(BridgeError::new(
            "invalid_relay_config",
            "Base URL 与 API Key 需要同时填写；两者留空则使用 ChatGPT 登录",
        ));
    }
    if has_base_url {
        validate_relay_base_url(&config.relay_base_url)?;
    }

    Ok(config)
}

fn validate_relay_base_url(value: &str) -> Result<(), BridgeError> {
    let lower = value.to_ascii_lowercase();
    let authority = if lower.starts_with("https://") {
        &value["https://".len()..]
    } else if lower.starts_with("http://") {
        &value["http://".len()..]
    } else {
        return Err(BridgeError::new(
            "invalid_relay_config",
            "中转站 Base URL 仅支持 HTTP 或 HTTPS",
        ));
    };
    if value
        .chars()
        .any(|character| character.is_whitespace() || character.is_control())
        || value.contains('@')
    {
        return Err(BridgeError::new(
            "invalid_relay_config",
            "中转站 Base URL 格式无效，且不能包含账号信息",
        ));
    }
    let host = authority.split(['/', '?', '#']).next().unwrap_or_default();
    if host.is_empty() || host == ":" {
        return Err(BridgeError::new(
            "invalid_relay_config",
            "中转站 Base URL 缺少主机名",
        ));
    }
    Ok(())
}

fn runtime_config_path(codex_home: &Path) -> PathBuf {
    codex_home.join("scibento_runtime.json")
}

fn load_runtime_config(codex_home: &Path) -> CodexRuntimeConfig {
    fs::read(runtime_config_path(codex_home))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .and_then(|config| normalize_runtime_config(config).ok())
        .unwrap_or_default()
}

fn render_codex_config(config: &CodexRuntimeConfig) -> Result<Option<String>, BridgeError> {
    if !config.relay_enabled() && config.relay_model.is_empty() {
        return Ok(None);
    }

    let mut content = String::new();
    if config.relay_enabled() {
        content.push_str("model_provider = \"scibento_relay\"\n");
    }
    if !config.relay_model.is_empty() {
        content.push_str(&format!("model = {}\n", toml_string(&config.relay_model)?));
    }
    if config.relay_enabled() {
        content.push_str("\n[model_providers.scibento_relay]\n");
        content.push_str("name = \"SciBento Relay\"\n");
        content.push_str(&format!(
            "base_url = {}\n",
            toml_string(&config.relay_base_url)?
        ));
        content.push_str("env_key = \"SCIBENTO_RELAY_API_KEY\"\n");
        content.push_str("wire_api = \"responses\"\n");
    }
    Ok(Some(content))
}

fn toml_string(value: &str) -> Result<String, BridgeError> {
    serde_json::to_string(value)
        .map_err(|error| BridgeError::new("config_encode_error", error.to_string()))
}

fn write_runtime_config_files(
    codex_home: &Path,
    config: &CodexRuntimeConfig,
) -> Result<(), BridgeError> {
    let config_path = codex_home.join("config.toml");
    match render_codex_config(config)? {
        Some(content) => write_private_file(&config_path, content.as_bytes())?,
        None => remove_if_exists(&config_path)?,
    }

    let runtime_path = runtime_config_path(codex_home);
    if config.relay_enabled() || !config.relay_model.is_empty() {
        let json = serde_json::to_vec_pretty(config)
            .map_err(|error| BridgeError::new("config_encode_error", error.to_string()))?;
        write_private_file(&runtime_path, &json)?;
    } else {
        remove_if_exists(&runtime_path)?;
    }
    Ok(())
}

fn write_private_file(path: &Path, bytes: &[u8]) -> Result<(), BridgeError> {
    fs::write(path, bytes).map_err(|error| {
        BridgeError::new(
            "filesystem_error",
            format!("无法写入 {}：{error}", path.display()),
        )
    })?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600)).map_err(|error| {
            BridgeError::new(
                "filesystem_error",
                format!("无法保护 {}：{error}", path.display()),
            )
        })?;
    }
    Ok(())
}

fn remove_if_exists(path: &Path) -> Result<(), BridgeError> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(BridgeError::new(
            "filesystem_error",
            format!("无法清理 {}：{error}", path.display()),
        )),
    }
}

pub struct CodexBridge {
    app: AppHandle,
    codex_home: PathBuf,
    workspaces_dir: PathBuf,
    cache_dir: PathBuf,
    sink: Arc<dyn EventSink>,
    runtime_config: RwLock<CodexRuntimeConfig>,
    connection: Mutex<Option<(Arc<CodexClient>, CodexRuntimeConfig)>>,
    login_child: StdMutex<Option<CommandChild>>,
    shutting_down: AtomicBool,
}

impl CodexBridge {
    pub fn new(app: AppHandle) -> Result<Self, BridgeError> {
        let app_data_dir = app
            .path()
            .app_data_dir()
            .map_err(|error| BridgeError::new("app_data_error", error.to_string()))?;
        let codex_home = app_data_dir.join("codex_home");
        let workspaces_dir = app_data_dir.join("workspaces");
        let cache_dir = app_data_dir.join("cache");

        for directory in [&codex_home, &workspaces_dir, &cache_dir] {
            fs::create_dir_all(directory).map_err(|error| {
                BridgeError::new(
                    "filesystem_error",
                    format!("无法创建 {}：{error}", directory.display()),
                )
            })?;
        }

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&codex_home, fs::Permissions::from_mode(0o700)).map_err(
                |error| {
                    BridgeError::new(
                        "filesystem_error",
                        format!("无法保护隔离的 CODEX_HOME：{error}"),
                    )
                },
            )?;
        }

        let runtime_config = load_runtime_config(&codex_home);
        write_runtime_config_files(&codex_home, &runtime_config)?;

        let sink: Arc<dyn EventSink> = Arc::new(TauriEventSink { app: app.clone() });
        Ok(Self {
            app,
            codex_home,
            workspaces_dir,
            cache_dir,
            sink,
            runtime_config: RwLock::new(runtime_config),
            connection: Mutex::new(None),
            login_child: StdMutex::new(None),
            shutting_down: AtomicBool::new(false),
        })
    }

    pub async fn run_turn(&self, request: RunTurnRequest) -> Result<TurnOutcome, BridgeError> {
        if self.shutting_down.load(Ordering::SeqCst) {
            return Err(BridgeError::new(
                "shutting_down",
                "应用正在退出，无法启动新任务",
            ));
        }

        let client = self.ensure_client().await?;
        let thread = if let Some(thread_id) = request.thread_id.as_deref() {
            let thread = client.thread_context(thread_id).await.ok_or_else(|| {
                BridgeError::new(
                    "thread_not_found",
                    "找不到该 Codex 会话，请重新发起一轮任务",
                )
            })?;
            client
                .set_thread_workspace_id(thread_id, request.workspace_id.clone())
                .await;
            client
                .set_thread_permission(thread_id, request.permission_mode)
                .await;
            thread
        } else if let Some(project_path) = request
            .project_path
            .as_deref()
            .map(str::trim)
            .filter(|path| !path.is_empty())
        {
            let project_dir = canonical_or_error(Path::new(project_path), "project")?;
            if !project_dir.is_dir() {
                return Err(BridgeError::new(
                    "invalid_project_path",
                    "选择的项目路径不是文件夹",
                ));
            }
            client
                .start_thread(
                    &project_dir,
                    request.workspace_id.clone(),
                    request.permission_mode,
                )
                .await?
        } else {
            let workspace_id = validate_workspace_id(request.workspace_id.as_deref())?;
            let workspace_dir = self.prepare_workspace(&workspace_id)?;
            client
                .start_thread(&workspace_dir, Some(workspace_id), request.permission_mode)
                .await?
        };

        client.run_turn(&thread, &request).await
    }

    pub async fn respond_approval(
        &self,
        request_id: &str,
        approved: bool,
    ) -> Result<(), BridgeError> {
        let client = self
            .connection
            .lock()
            .await
            .as_ref()
            .map(|(client, _)| client.clone())
            .ok_or_else(|| BridgeError::new("not_connected", "Codex 桥接尚未启动"))?;
        client.respond_approval(request_id, approved).await
    }

    pub async fn diagnostics(&self) -> Vec<String> {
        let desired = self.runtime_config.read().await.clone();
        let mut lines = vec![format!("已保存配置：{}", desired.summary())];
        let active = self
            .connection
            .lock()
            .await
            .as_ref()
            .map(|(client, config)| (client.clone(), config.clone()));
        if let Some((client, active_config)) = active {
            if active_config != desired {
                lines.push(format!("当前进程配置：{}", active_config.summary()));
            }
            lines.extend(client.diagnostics.lock().await.iter().cloned());
        }
        lines
    }

    pub async fn save_runtime_config(&self, config: CodexRuntimeConfig) -> Result<(), BridgeError> {
        if self.shutting_down.load(Ordering::SeqCst) {
            return Err(BridgeError::new(
                "shutting_down",
                "应用正在退出，无法保存配置",
            ));
        }
        let normalized = normalize_runtime_config(config)?;
        write_runtime_config_files(&self.codex_home, &normalized)?;
        *self.runtime_config.write().await = normalized;
        Ok(())
    }

    pub fn start_chatgpt_login(&self) -> Result<(), BridgeError> {
        if self.shutting_down.load(Ordering::SeqCst) {
            return Err(BridgeError::new(
                "shutting_down",
                "应用正在退出，无法启动登录",
            ));
        }

        if let Some(previous) = self
            .login_child
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .take()
        {
            let _ = previous.kill();
        }

        let command = self
            .app
            .shell()
            .sidecar("codex")
            .map_err(|error| {
                BridgeError::new(
                    "sidecar_unavailable",
                    format!("找不到内置 codex sidecar：{error}"),
                )
            })?
            .args(["login"])
            .env("CODEX_HOME", &self.codex_home)
            .current_dir(&self.codex_home)
            .set_process_group(true)
            .kill_on_drop(true);
        let command = with_sidecar_directory_on_path(command);
        let (mut receiver, child) = command.spawn().map_err(|error| {
            BridgeError::new(
                "login_spawn_failed",
                format!("无法启动 ChatGPT 登录：{error}"),
            )
        })?;
        *self
            .login_child
            .lock()
            .unwrap_or_else(|error| error.into_inner()) = Some(child);

        let app = self.app.clone();
        tauri::async_runtime::spawn(async move {
            while let Some(event) = receiver.recv().await {
                match event {
                    CommandEvent::Stdout(line) | CommandEvent::Stderr(line) => {
                        let text = String::from_utf8_lossy(&line).trim().to_owned();
                        if !text.is_empty() {
                            let _ = app.emit("auth:progress", text);
                        }
                    }
                    CommandEvent::Error(message) => {
                        let _ = app.emit(
                            "auth:completed",
                            AuthCompletedPayload {
                                success: false,
                                message,
                            },
                        );
                        break;
                    }
                    CommandEvent::Terminated(payload) => {
                        let success = payload.code == Some(0);
                        let _ = app.emit(
                            "auth:completed",
                            AuthCompletedPayload {
                                success,
                                message: if success {
                                    "ChatGPT 登录完成".to_owned()
                                } else {
                                    "ChatGPT 登录未完成".to_owned()
                                },
                            },
                        );
                        break;
                    }
                    _ => {}
                }
            }
        });
        Ok(())
    }

    async fn ensure_client(&self) -> Result<Arc<CodexClient>, BridgeError> {
        let desired_config = self.runtime_config.read().await.clone();
        let mut connection = self.connection.lock().await;
        if let Some((client, active_config)) = connection.as_ref()
            && !client.is_closed()
            && active_config == &desired_config
        {
            return Ok(client.clone());
        }
        if let Some((previous, _)) = connection.take() {
            previous.shutdown().await;
        }

        let client = self.spawn_client(&desired_config).await?;
        *connection = Some((client.clone(), desired_config));
        Ok(client)
    }

    async fn spawn_client(
        &self,
        runtime_config: &CodexRuntimeConfig,
    ) -> Result<Arc<CodexClient>, BridgeError> {
        let (outbound, outbound_receiver) = mpsc::unbounded_channel();
        let client = CodexClient::detached(outbound, self.sink.clone());

        let command = self
            .app
            .shell()
            .sidecar("codex")
            .map_err(|error| {
                BridgeError::new(
                    "sidecar_unavailable",
                    format!("找不到内置 codex sidecar：{error}"),
                )
            })?
            .args(["app-server"])
            .env("CODEX_HOME", &self.codex_home)
            .env("UV_CACHE_DIR", self.cache_dir.join("uv"))
            .env("XDG_CACHE_HOME", self.cache_dir.join("xdg"))
            .env("MPLCONFIGDIR", self.cache_dir.join("matplotlib"))
            .current_dir(&self.workspaces_dir)
            .set_process_group(true)
            .kill_on_drop(true);
        let command = if runtime_config.relay_enabled() {
            command.env("SCIBENTO_RELAY_API_KEY", &runtime_config.relay_api_key)
        } else {
            command
        };
        let command = with_sidecar_directory_on_path(command);

        let (event_receiver, child) = command.spawn().map_err(|error| {
            BridgeError::new(
                "sidecar_spawn_failed",
                format!("无法启动内置 codex：{error}"),
            )
        })?;

        let writer_client = Arc::downgrade(&client);
        let writer = tokio::spawn(async move {
            writer_loop(child, outbound_receiver, writer_client).await;
        });

        let reader_client = client.clone();
        let reader = tokio::spawn(async move {
            reader_loop(event_receiver, reader_client).await;
        });
        client.attach_tasks(reader, writer);

        client
            .push_diagnostic(format!(
                "Codex sidecar 已启动：{}",
                runtime_config.summary()
            ))
            .await;
        if let Err(error) = client.initialize().await {
            client.shutdown().await;
            return Err(error);
        }
        Ok(client)
    }

    fn prepare_workspace(&self, workspace_id: &str) -> Result<PathBuf, BridgeError> {
        let workspace = self.workspaces_dir.join(workspace_id);
        fs::create_dir_all(&workspace).map_err(|error| {
            BridgeError::new("filesystem_error", format!("无法创建会话工作区：{error}"))
        })?;

        let agents_path = workspace.join("AGENTS.md");
        if fs::read_to_string(&agents_path).ok().as_deref() == Some(LEGACY_WORKSPACE_AGENTS) {
            let _ = fs::remove_file(&agents_path);
        }

        canonical_or_error(&workspace, "workspace")
    }

    pub fn cleanup_blocking(&self) {
        tauri::async_runtime::block_on(async {
            self.cleanup().await;
        });
    }

    async fn cleanup(&self) {
        if self.shutting_down.swap(true, Ordering::SeqCst) {
            return;
        }
        let client = self.connection.lock().await.take();
        if let Some((client, _)) = client {
            client.shutdown().await;
        }
        if let Some(login_child) = self
            .login_child
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .take()
        {
            let _ = login_child.kill();
        }
    }
}

async fn reader_loop(
    mut event_receiver: tauri::async_runtime::Receiver<CommandEvent>,
    client: Arc<CodexClient>,
) {
    while let Some(event) = event_receiver.recv().await {
        match event {
            CommandEvent::Stdout(line) => client.handle_line(line).await,
            CommandEvent::Stderr(line) => client.handle_stderr(line).await,
            CommandEvent::Error(message) => {
                client
                    .push_diagnostic(format!("sidecar error: {message}"))
                    .await;
                let emit_error = !client.intentional_shutdown.load(Ordering::SeqCst);
                client
                    .close_with(
                        BridgeError::new("sidecar_error", "Codex 服务运行异常，请重新运行任务。"),
                        emit_error,
                    )
                    .await;
                break;
            }
            CommandEvent::Terminated(payload) => {
                client
                    .push_diagnostic(format!(
                        "codex terminated: code={:?} signal={:?}",
                        payload.code, payload.signal
                    ))
                    .await;
                let emit_error = !client.intentional_shutdown.load(Ordering::SeqCst);
                client
                    .close_with(
                        BridgeError::new("sidecar_exited", "Codex 服务已退出，请重新运行任务。"),
                        emit_error,
                    )
                    .await;
                break;
            }
            _ => {}
        }
    }
}

async fn writer_loop(
    mut child: CommandChild,
    mut outbound_receiver: mpsc::UnboundedReceiver<Outbound>,
    client: std::sync::Weak<CodexClient>,
) {
    while let Some(message) = outbound_receiver.recv().await {
        match message {
            Outbound::Frame(frame) => {
                if let Err(error) = child.write(frame.as_bytes()) {
                    if let Some(client) = client.upgrade() {
                        client
                            .push_diagnostic(format!("写入 codex stdin 失败：{error}"))
                            .await;
                        let emit_error = !client.intentional_shutdown.load(Ordering::SeqCst);
                        client
                            .close_with(
                                BridgeError::new(
                                    "sidecar_write_failed",
                                    "无法向 Codex 服务发送请求，请重新运行任务。",
                                ),
                                emit_error,
                            )
                            .await;
                    }
                    let _ = child.kill();
                    return;
                }
            }
            Outbound::Shutdown(sender) => {
                let result = child.kill().map_err(|error| error.to_string());
                let _ = sender.send(result);
                return;
            }
        }
    }

    // Dropping the writer task also drops the process tree if the bridge is torn down abruptly.
    let _ = child.kill();
}

fn closed_error() -> BridgeError {
    BridgeError::new("client_closed", "Codex 连接已关闭")
}

fn compose_user_prompt(prompt: &str, paper_context: Option<&str>) -> String {
    match paper_context
        .map(str::trim)
        .filter(|context| !context.is_empty())
    {
        Some(context) => format!(
            "<paper_context>\n{context}\n</paper_context>\n\n<user_question>\n{}\n</user_question>",
            prompt.trim()
        ),
        None => prompt.to_owned(),
    }
}

fn prepare_context_file(
    thread: &ThreadContext,
    file: &PaperContextFile,
) -> Result<Value, BridgeError> {
    let valid_name = !file.name.is_empty()
        && file.name.len() <= 80
        && !file.name.starts_with('.')
        && !file.name.contains("..")
        && file.name.chars().all(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '.' | '_' | '-')
        });
    if !valid_name {
        return Err(BridgeError::new(
            "invalid_context_file",
            "上下文文件名不合法",
        ));
    }
    let path = thread.workspace_root.join(&file.name);
    fs::write(&path, file.content.as_bytes()).map_err(|error| {
        BridgeError::new(
            "context_file_write_failed",
            format!("无法写入论文上下文文件：{error}"),
        )
    })?;
    Ok(json!({
        "type": "mention",
        "name": file.name,
        "path": path_to_string(&path)?,
    }))
}

fn canonical_or_error(path: &Path, label: &str) -> Result<PathBuf, BridgeError> {
    fs::canonicalize(path).map_err(|error| {
        BridgeError::new(
            "filesystem_error",
            format!("无法解析 {label} {}：{error}", path.display()),
        )
    })
}

fn path_to_string(path: &Path) -> Result<String, BridgeError> {
    path.to_str()
        .map(str::to_owned)
        .ok_or_else(|| BridgeError::new("invalid_path", "路径不是有效的 UTF-8"))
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

fn apply_thread_permission(params: &mut Map<String, Value>, mode: CodexPermissionMode) {
    let (approval_policy, sandbox) = match mode {
        CodexPermissionMode::Default => return,
        CodexPermissionMode::ReadOnly => ("on-request", "read-only"),
        CodexPermissionMode::Workspace => ("on-request", "workspace-write"),
        CodexPermissionMode::DangerFullAccess => ("never", "danger-full-access"),
    };
    params.insert(
        "approvalPolicy".into(),
        Value::String(approval_policy.to_owned()),
    );
    params.insert("sandbox".into(), Value::String(sandbox.to_owned()));
}

fn apply_turn_permission(
    params: &mut Map<String, Value>,
    thread: &ThreadContext,
    mode: CodexPermissionMode,
) -> Result<(), BridgeError> {
    let (approval_policy, sandbox_policy) = match mode {
        CodexPermissionMode::Default => return Ok(()),
        CodexPermissionMode::ReadOnly => (
            "on-request",
            json!({
                "type": "readOnly",
                "networkAccess": false,
            }),
        ),
        CodexPermissionMode::Workspace => (
            "on-request",
            json!({
                "type": "workspaceWrite",
                "writableRoots": [path_to_string(&thread.workspace_root)?],
                "networkAccess": false,
                "excludeTmpdirEnvVar": false,
                "excludeSlashTmp": false,
            }),
        ),
        CodexPermissionMode::DangerFullAccess => ("never", json!({ "type": "dangerFullAccess" })),
    };
    params.insert(
        "approvalPolicy".into(),
        Value::String(approval_policy.to_owned()),
    );
    params.insert("sandboxPolicy".into(), sandbox_policy);
    Ok(())
}

fn validate_workspace_id(requested: Option<&str>) -> Result<String, BridgeError> {
    let Some(value) = requested else {
        return Ok(Uuid::new_v4().simple().to_string());
    };
    let valid = !value.is_empty()
        && value.len() <= 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'));
    if !valid {
        return Err(BridgeError::new(
            "invalid_workspace_id",
            "workspaceId 只能包含 1-64 个 ASCII 字母、数字、连字符或下划线",
        ));
    }
    Ok(value.to_owned())
}

fn build_turn_outcome(thread_id: &str, turn_id: &str, completed: Value) -> TurnOutcome {
    let status = completed
        .pointer("/turn/status")
        .and_then(Value::as_str)
        .or_else(|| completed.get("status").and_then(Value::as_str))
        .unwrap_or("completed")
        .to_owned();
    TurnOutcome {
        thread_id: thread_id.to_owned(),
        turn_id: turn_id.to_owned(),
        status,
        completed,
    }
}

fn completion_key(params: &Value) -> Option<(String, String)> {
    let thread_id = params.get("threadId")?.as_str()?.to_owned();
    let turn_id = params
        .pointer("/turn/id")
        .and_then(Value::as_str)
        .or_else(|| params.get("turnId").and_then(Value::as_str))?
        .to_owned();
    Some((thread_id, turn_id))
}

fn completion_matches(params: &Value, thread_id: &str, turn_id: &str) -> bool {
    completion_key(params).is_some_and(|(event_thread, event_turn)| {
        event_thread == thread_id && event_turn == turn_id
    })
}

fn item_progress_text(params: &Value) -> Option<&'static str> {
    match params.pointer("/item/type").and_then(Value::as_str)? {
        "reasoning" => Some("Codex · reasoning"),
        "commandExecution" => Some("Codex · commandExecution"),
        "fileChange" => Some("Codex · fileChange"),
        "mcpToolCall" => Some("Codex · mcpToolCall"),
        "dynamicToolCall" => Some("Codex · dynamicToolCall"),
        "imageGeneration" => Some("Codex · imageGeneration"),
        "webSearch" => Some("Codex · webSearch"),
        "agentMessage" => Some("Codex · agentMessage"),
        _ => None,
    }
}

fn request_id_to_string(id: &Value) -> String {
    match id {
        Value::String(value) => value.clone(),
        _ => id.to_string(),
    }
}

fn is_approval_method(method: &str) -> bool {
    matches!(
        method,
        "item/commandExecution/requestApproval"
            | "item/fileChange/requestApproval"
            | "item/permissions/requestApproval"
            | "applyPatchApproval"
            | "execCommandApproval"
    )
}

fn manual_approval_response(
    method: &str,
    params: &Value,
    approved: bool,
) -> Result<Value, BridgeError> {
    match method {
        "item/commandExecution/requestApproval" | "item/fileChange/requestApproval" => {
            Ok(json!({ "decision": if approved { "accept" } else { "decline" } }))
        }
        "item/permissions/requestApproval" => {
            let permissions = if approved {
                params
                    .get("permissions")
                    .cloned()
                    .unwrap_or_else(|| json!({}))
            } else {
                json!({})
            };
            Ok(json!({
                "permissions": permissions,
                "scope": "turn",
            }))
        }
        "applyPatchApproval" | "execCommandApproval" => {
            if approved {
                Ok(json!({ "decision": "approved" }))
            } else {
                Ok(json!({
                    "decision": {
                        "denied": {
                            "rejection": "User denied the request.",
                        }
                    }
                }))
            }
        }
        _ => Err(BridgeError::new(
            "approval_unsupported",
            "不支持的审批请求类型",
        )),
    }
}

fn human_approval_summary(method: &str, params: &Value) -> String {
    let summary = match method {
        "item/commandExecution/requestApproval" => {
            if let Some(host) = params
                .pointer("/networkApprovalContext/host")
                .and_then(Value::as_str)
            {
                format!("Codex 请求访问网络：{host}")
            } else {
                let command = params
                    .get("command")
                    .and_then(Value::as_str)
                    .filter(|value| !value.trim().is_empty());
                match command {
                    Some(command) => format!("Codex 请求执行命令：{command}"),
                    None => "Codex 请求执行一条命令".to_owned(),
                }
            }
        }
        "execCommandApproval" => {
            let command = params
                .get("command")
                .and_then(Value::as_array)
                .map(|parts| {
                    parts
                        .iter()
                        .filter_map(Value::as_str)
                        .collect::<Vec<_>>()
                        .join(" ")
                })
                .filter(|value| !value.is_empty())
                .unwrap_or_else(|| "未知命令".into());
            format!("Codex 请求执行命令：{command}")
        }
        "item/fileChange/requestApproval" | "applyPatchApproval" => {
            match params.get("reason").and_then(Value::as_str) {
                Some(reason) if !reason.trim().is_empty() => {
                    format!("Codex 请求修改文件：{reason}")
                }
                _ => "Codex 请求修改文件".to_owned(),
            }
        }
        "item/permissions/requestApproval" => {
            let mut parts = Vec::new();
            let permissions = params.get("permissions").unwrap_or(&Value::Null);
            if let Some(read) = permissions
                .pointer("/fileSystem/read")
                .and_then(Value::as_array)
                .filter(|items| !items.is_empty())
            {
                let paths = read
                    .iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join("、");
                parts.push(format!("读取 {paths}"));
            }
            if let Some(write) = permissions
                .pointer("/fileSystem/write")
                .and_then(Value::as_array)
                .filter(|items| !items.is_empty())
            {
                let paths = write
                    .iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join("、");
                parts.push(format!("写入 {paths}"));
            }
            if permissions
                .pointer("/network/enabled")
                .and_then(Value::as_bool)
                == Some(true)
            {
                parts.push("访问网络".into());
            }
            if parts.is_empty() {
                "Codex 请求额外权限".into()
            } else {
                format!("Codex 请求额外权限：{}", parts.join("；"))
            }
        }
        _ => "Codex 请求确认操作".into(),
    };
    truncate_summary(&summary, 500)
}

fn truncate_summary(input: &str, max_chars: usize) -> String {
    let clean = input
        .chars()
        .map(|character| {
            if character.is_control() && !matches!(character, '\n' | '\t') {
                ' '
            } else {
                character
            }
        })
        .collect::<String>();
    if clean.chars().count() <= max_chars {
        return clean;
    }
    let mut shortened = clean
        .chars()
        .take(max_chars.saturating_sub(1))
        .collect::<String>();
    shortened.push('…');
    shortened
}

fn auto_command_approval(params: &Value, thread: &ThreadContext) -> bool {
    let kind = params
        .get("kind")
        .and_then(Value::as_str)
        .unwrap_or("command");
    if kind != "command" {
        return false;
    }
    if let Some(environment_id) = params.get("environmentId").and_then(Value::as_str)
        && environment_id != "local"
    {
        return false;
    }
    if params
        .get("networkApprovalContext")
        .is_some_and(|value| !value.is_null())
    {
        return false;
    }
    if params
        .get("additionalPermissions")
        .is_some_and(|value| !value.is_null())
    {
        return false;
    }

    let Some(cwd) = resolve_approval_cwd(params.get("cwd").and_then(Value::as_str), thread) else {
        return false;
    };
    let Some(command) = params.get("command").and_then(Value::as_str) else {
        return false;
    };

    if thread.permission_mode != CodexPermissionMode::ReadOnly
        && command_string_is_uv_plot(command, &cwd, &thread.workspace_root)
    {
        return true;
    }

    let actions = params
        .get("commandActions")
        .and_then(Value::as_array)
        .filter(|actions| !actions.is_empty());
    command_string_is_read_only(command, &cwd, &thread.workspace_root, actions)
}

fn auto_legacy_exec_approval(params: &Value, thread: &ThreadContext) -> bool {
    let Some(cwd) = resolve_approval_cwd(params.get("cwd").and_then(Value::as_str), thread) else {
        return false;
    };
    let Some(command) = params.get("command").and_then(Value::as_array) else {
        return false;
    };
    let Some(command) = command
        .iter()
        .map(|part| part.as_str().map(str::to_owned))
        .collect::<Option<Vec<_>>>()
    else {
        return false;
    };
    if command.is_empty() {
        return false;
    }

    if thread.permission_mode != CodexPermissionMode::ReadOnly
        && legacy_command_is_uv_plot(&command, &cwd, &thread.workspace_root)
    {
        return true;
    }

    let actions = params
        .get("parsedCmd")
        .and_then(Value::as_array)
        .filter(|actions| !actions.is_empty());
    legacy_command_is_read_only(&command, &cwd, &thread.workspace_root, actions)
}

fn auto_permissions_approval(params: &Value, thread: &ThreadContext) -> Option<Value> {
    let cwd = resolve_approval_cwd(params.get("cwd").and_then(Value::as_str), thread)?;
    let permissions = params.get("permissions")?.as_object()?;

    if permissions
        .get("network")
        .and_then(|network| network.get("enabled"))
        .and_then(Value::as_bool)
        == Some(true)
    {
        return None;
    }

    let file_system = permissions.get("fileSystem").and_then(Value::as_object);
    let mut saw_path = false;

    if let Some(file_system) = file_system {
        if file_system
            .get("write")
            .and_then(Value::as_array)
            .is_some_and(|items| !items.is_empty())
        {
            return None;
        }

        if let Some(read_paths) = file_system.get("read").and_then(Value::as_array) {
            for raw_path in read_paths {
                let raw_path = raw_path.as_str()?;
                path_within_root(raw_path, &cwd, &thread.workspace_root)?;
                saw_path = true;
            }
        }

        if let Some(entries) = file_system.get("entries").and_then(Value::as_array) {
            for entry in entries {
                if entry.get("access").and_then(Value::as_str) != Some("read") {
                    return None;
                }
                let path = entry.get("path")?;
                match path.get("type").and_then(Value::as_str) {
                    Some("path") => {
                        let raw_path = path.get("path").and_then(Value::as_str)?;
                        path_within_root(raw_path, &cwd, &thread.workspace_root)?;
                    }
                    Some("special")
                        if path.pointer("/value/kind").and_then(Value::as_str)
                            == Some("project_roots")
                            && path.pointer("/value/subpath").is_none_or(Value::is_null) => {}
                    _ => return None,
                }
                saw_path = true;
            }
        }
    }

    if !saw_path {
        return None;
    }

    Some(json!({
        "permissions": params.get("permissions").cloned().unwrap_or_else(|| json!({})),
        "scope": "turn",
    }))
}

fn resolve_approval_cwd(requested: Option<&str>, thread: &ThreadContext) -> Option<PathBuf> {
    let raw = requested
        .map(PathBuf::from)
        .unwrap_or_else(|| thread.workspace_root.clone());
    let absolute = if raw.is_absolute() {
        raw
    } else {
        thread.workspace_root.join(raw)
    };
    let resolved = fs::canonicalize(&absolute).ok()?;
    is_within(&resolved, &thread.workspace_root).then_some(resolved)
}

fn path_within_root(raw_path: &str, cwd: &Path, root: &Path) -> Option<PathBuf> {
    if raw_path.is_empty() || raw_path.contains('\0') {
        return None;
    }
    if is_unc_or_device_path(raw_path) {
        return None;
    }
    let glob_check = raw_path
        .strip_prefix(r"\\?\")
        .or_else(|| raw_path.strip_prefix("//?/"))
        .unwrap_or(raw_path);
    if glob_check.to_ascii_lowercase().starts_with(r"unc\")
        || glob_check.starts_with(r"\\")
        || glob_check.starts_with("//")
        || glob_check
            .chars()
            .any(|character| matches!(character, '*' | '?' | '[' | ']'))
    {
        return None;
    }
    let raw = Path::new(raw_path);
    if has_windows_drive_prefix(raw_path) && !raw.is_absolute() {
        return None;
    }
    let joined = if raw.is_absolute() {
        raw.to_path_buf()
    } else {
        cwd.join(raw)
    };
    let normalized = canonicalize_or_nearest(&joined)?;
    let result = is_within(&normalized, root);
    result.then_some(normalized)
}

fn canonicalize_or_nearest(path: &Path) -> Option<PathBuf> {
    let normalized = normalize_lexical(path);
    let mut cursor = normalized.as_path();
    let mut suffix = Vec::new();

    loop {
        if let Ok(canonical) = fs::canonicalize(cursor) {
            let mut resolved = canonical;
            for component in suffix.iter().rev() {
                resolved.push(component);
            }
            return Some(resolved);
        }
        let name = cursor.file_name()?.to_os_string();
        suffix.push(name);
        cursor = cursor.parent()?;
    }
}

fn normalize_lexical(path: &Path) -> PathBuf {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Prefix(prefix) => normalized.push(prefix.as_os_str()),
            Component::RootDir => normalized.push(Path::new(std::path::MAIN_SEPARATOR_STR)),
            Component::CurDir => {}
            Component::ParentDir => {
                normalized.pop();
            }
            Component::Normal(part) => normalized.push(part),
        }
    }
    normalized
}

fn is_within(path: &Path, root: &Path) -> bool {
    path == root || path.starts_with(root)
}

fn read_actions_are_inside(actions: &[Value], cwd: &Path, root: &Path) -> bool {
    let mut count = 0usize;
    for action in actions {
        let Some(kind) = action.get("type").and_then(Value::as_str) else {
            return false;
        };
        match kind {
            "read" => {
                let Some(path) = action.get("path").and_then(Value::as_str) else {
                    return false;
                };
                if path_within_root(path, cwd, root).is_none() {
                    return false;
                }
            }
            "listFiles" | "list_files" | "search" => {
                if let Some(path) = action.get("path").and_then(Value::as_str)
                    && path_within_root(path, cwd, root).is_none()
                {
                    return false;
                }
            }
            _ => return false,
        }
        count += 1;
    }
    count > 0
}

fn command_string_is_read_only(
    command: &str,
    cwd: &Path,
    root: &Path,
    actions: Option<&Vec<Value>>,
) -> bool {
    if contains_shell_control(command) {
        return false;
    }
    let Some(tokens) = tokenize_simple_command(command) else {
        return false;
    };
    if let Some(inner) = shell_inner_command(&tokens) {
        return command_string_is_read_only(&inner, cwd, root, actions);
    }
    if !read_tokens_are_safe(&tokens) || !command_arguments_stay_contained(&tokens, cwd, root) {
        return false;
    }

    match actions {
        Some(actions) => read_actions_are_inside(actions, cwd, root),
        None => fallback_read_paths_are_inside(&tokens, cwd, root),
    }
}

fn legacy_command_is_read_only(
    command: &[String],
    cwd: &Path,
    root: &Path,
    actions: Option<&Vec<Value>>,
) -> bool {
    if let Some(inner) = shell_inner_command(command) {
        return command_string_is_read_only(&inner, cwd, root, actions);
    }

    if !read_tokens_are_safe(command) || !command_arguments_stay_contained(command, cwd, root) {
        return false;
    }

    match actions {
        Some(actions) => read_actions_are_inside(actions, cwd, root),
        None => fallback_read_paths_are_inside(command, cwd, root),
    }
}

fn read_tokens_are_safe(tokens: &[String]) -> bool {
    let Some(executable) = tokens.first() else {
        return false;
    };
    let name = command_basename(executable);
    let safe_commands: HashSet<&str> = [
        "cat",
        "head",
        "tail",
        "ls",
        "stat",
        "wc",
        "file",
        "pwd",
        "du",
        "df",
        "readlink",
        "realpath",
        "grep",
        "egrep",
        "fgrep",
        "rg",
        "find",
        "cut",
        "nl",
        "column",
        "md5sum",
        "sha1sum",
        "sha256sum",
        "sha512sum",
        "od",
        "hexdump",
        "strings",
        "get-content",
        "gc",
        "type",
        "get-childitem",
        "gci",
        "dir",
        "get-item",
        "gi",
        "select-string",
        "sls",
        "findstr",
    ]
    .into_iter()
    .collect();

    if !safe_commands.contains(name.as_str()) && name != "sed" {
        return false;
    }

    let arguments = &tokens[1..];
    if arguments
        .iter()
        .any(|argument| argument == "--output" || argument == "--output-file")
    {
        return false;
    }

    match name.as_str() {
        "sed" => sed_tokens_are_read_only(arguments),
        "find" => !arguments.iter().any(|argument| {
            matches!(
                argument.as_str(),
                "-delete" | "-exec" | "-execdir" | "-ok" | "-okdir" | "-fls"
            ) || argument.starts_with("-fprint")
        }),
        "grep" | "egrep" | "fgrep" | "rg" => !arguments
            .iter()
            .any(|argument| argument == "--pre" || argument.starts_with("--pre=")),
        "tail" => !arguments.iter().any(|argument| {
            argument == "-f" || argument == "--follow" || argument.starts_with("--follow=")
        }),
        "sort" | "uniq" => false,
        _ => true,
    }
}

fn sed_tokens_are_read_only(arguments: &[String]) -> bool {
    let mut scripts = Vec::new();
    let mut explicit_script = false;
    let mut index = 0usize;

    while index < arguments.len() {
        let argument = &arguments[index];
        if argument == "--" {
            break;
        }
        if argument == "-i" || argument.starts_with("--in-place") || argument.starts_with("-i") {
            return false;
        }
        if argument == "-e" || argument == "--expression" {
            let Some(script) = arguments.get(index + 1) else {
                return false;
            };
            scripts.push(script.as_str());
            explicit_script = true;
            index += 2;
            continue;
        }
        if let Some(script) = argument.strip_prefix("--expression=") {
            scripts.push(script);
            explicit_script = true;
            index += 1;
            continue;
        }
        if let Some(flags) = argument.strip_prefix('-') {
            if flags.len() > 1 && !flags.starts_with('-') && flags.chars().any(|flag| flag == 'i') {
                return false;
            }
            index += 1;
            continue;
        }
        if !explicit_script && scripts.is_empty() {
            scripts.push(argument.as_str());
        }
        index += 1;
    }

    !scripts.is_empty()
        && scripts.iter().all(|script| {
            !script
                .chars()
                .any(|character| matches!(character, 'e' | 'E' | 'w' | 'W' | 'r' | 'R'))
        })
}

fn fallback_read_paths_are_inside(tokens: &[String], cwd: &Path, root: &Path) -> bool {
    let Some(executable) = tokens.first() else {
        return false;
    };
    let name = command_basename(executable);
    let arguments = &tokens[1..];
    let paths = match name.as_str() {
        "cat" | "type" => simple_operand_paths(
            arguments,
            &["-n", "-b", "-s", "-v", "-e", "-t", "-A", "-E", "-T", "-u"],
        ),
        "head" | "tail" => head_tail_paths(arguments),
        "wc" => simple_operand_paths(arguments, &["-l", "-w", "-c", "-m", "-L"]),
        "ls" => simple_operand_paths(
            arguments,
            &[
                "-l",
                "-a",
                "-h",
                "-R",
                "-r",
                "-t",
                "-S",
                "-p",
                "-A",
                "-d",
                "-F",
                "--all",
                "--almost-all",
                "--human-readable",
                "--recursive",
            ],
        ),
        "pwd" => {
            if arguments
                .iter()
                .all(|argument| matches!(argument.as_str(), "-L" | "-P"))
            {
                Some(vec![cwd.to_path_buf()])
            } else {
                None
            }
        }
        "get-content" | "gc" => powershell_paths(arguments, &["-Path", "-LiteralPath"], &["-Raw"]),
        "get-childitem" | "gci" | "dir" => powershell_paths(
            arguments,
            &["-Path", "-LiteralPath"],
            &["-Recurse", "-File", "-Directory", "-Force", "-Name"],
        ),
        _ => None,
    };

    let Some(paths) = paths else {
        return false;
    };
    if paths.is_empty() {
        return name == "pwd" || matches!(name.as_str(), "ls" | "get-childitem" | "gci" | "dir");
    }
    paths.iter().all(|path| {
        let raw = path.to_string_lossy();
        path_within_root(&raw, cwd, root).is_some()
    })
}

fn simple_operand_paths(arguments: &[String], allowed_flags: &[&str]) -> Option<Vec<PathBuf>> {
    let mut paths = Vec::new();
    let mut options_done = false;
    for argument in arguments {
        if !options_done && argument == "--" {
            options_done = true;
            continue;
        }
        if !options_done && argument.starts_with('-') {
            if argument.starts_with("--") {
                if allowed_flags.contains(&argument.as_str()) {
                    continue;
                }
                return None;
            }
            if argument.len() > 1
                && argument[1..]
                    .chars()
                    .all(|flag| allowed_flags.contains(&format!("-{flag}").as_str()))
            {
                continue;
            }
            return None;
        }
        paths.push(PathBuf::from(argument));
    }
    Some(paths)
}

fn head_tail_paths(arguments: &[String]) -> Option<Vec<PathBuf>> {
    let mut paths = Vec::new();
    let mut index = 0usize;
    while index < arguments.len() {
        let argument = &arguments[index];
        if argument == "-n" || argument == "-c" {
            let value = arguments.get(index + 1)?;
            if !value.chars().all(|character| character.is_ascii_digit()) {
                return None;
            }
            index += 2;
            continue;
        }
        if argument
            .strip_prefix("-n")
            .or_else(|| argument.strip_prefix("-c"))
            .is_some_and(|value| {
                !value.is_empty() && value.chars().all(|character| character.is_ascii_digit())
            })
            || argument.starts_with("--lines=")
            || argument.starts_with("--bytes=")
            || matches!(argument.as_str(), "-q" | "-v")
        {
            index += 1;
            continue;
        }
        if argument.starts_with('-') {
            return None;
        }
        paths.push(PathBuf::from(argument));
        index += 1;
    }
    Some(paths)
}

fn powershell_paths(
    arguments: &[String],
    path_flags: &[&str],
    bool_flags: &[&str],
) -> Option<Vec<PathBuf>> {
    let mut paths = Vec::new();
    let mut index = 0usize;
    while index < arguments.len() {
        let argument = &arguments[index];
        let lower = argument.to_ascii_lowercase();
        if path_flags
            .iter()
            .any(|flag| flag.eq_ignore_ascii_case(&lower))
        {
            paths.push(PathBuf::from(arguments.get(index + 1)?));
            index += 2;
            continue;
        }
        if bool_flags
            .iter()
            .any(|flag| flag.eq_ignore_ascii_case(&lower))
        {
            index += 1;
            continue;
        }
        if lower.starts_with('-') {
            return None;
        }
        paths.push(PathBuf::from(argument));
        index += 1;
    }
    Some(paths)
}

fn command_string_is_uv_plot(command: &str, cwd: &Path, root: &Path) -> bool {
    if contains_shell_control(command) {
        return false;
    }
    let Some(tokens) = tokenize_simple_command(command) else {
        return false;
    };
    if let Some(inner) = shell_inner_command(&tokens) {
        return command_string_is_uv_plot(&inner, cwd, root);
    }
    tokens_are_uv_plot(&tokens, cwd, root)
}

fn legacy_command_is_uv_plot(command: &[String], cwd: &Path, root: &Path) -> bool {
    if let Some(inner) = shell_inner_command(command) {
        return command_string_is_uv_plot(&inner, cwd, root);
    }
    tokens_are_uv_plot(command, cwd, root)
}

fn tokens_are_uv_plot(tokens: &[String], cwd: &Path, root: &Path) -> bool {
    if tokens.len() < 4 {
        return false;
    }
    if command_basename(&tokens[0]) != "uv" || tokens[1] != "run" {
        return false;
    }
    let python = command_basename(&tokens[2]);
    if !matches!(python.as_str(), "python" | "python3") {
        return false;
    }

    let mut index = 3usize;
    while index < tokens.len() {
        let argument = &tokens[index];
        match argument.as_str() {
            "-u" | "-B" | "-O" | "-OO" | "-I" | "-S" | "-E" | "-s" | "-q" => {
                index += 1;
            }
            "--" => {
                index += 1;
                break;
            }
            "-c" => {
                let Some(source) = tokens.get(index + 1) else {
                    return false;
                };
                return python_source_is_plot(source, None, cwd, root);
            }
            "-m" => return false,
            _ if argument.starts_with('-') => return false,
            _ => break,
        }
    }

    let Some(script) = tokens.get(index) else {
        return false;
    };
    if path_within_root(script, cwd, root).is_none() {
        return false;
    }
    if !tokens[index + 1..]
        .iter()
        .all(|argument| plot_argument_stays_contained(argument, cwd, root))
    {
        return false;
    }

    let raw_script = Path::new(script);
    let joined = if raw_script.is_absolute() {
        raw_script.to_path_buf()
    } else {
        cwd.join(raw_script)
    };
    let Ok(script_path) = fs::canonicalize(&joined) else {
        return false;
    };
    if !is_within(&script_path, root) {
        return false;
    }
    let Ok(metadata) = fs::metadata(&script_path) else {
        return false;
    };
    if !metadata.is_file() || metadata.len() > MAX_INSPECTED_SCRIPT_BYTES {
        return false;
    }
    let Ok(source) = fs::read_to_string(&script_path) else {
        return false;
    };
    python_source_is_plot(
        &source,
        script_path.file_stem().and_then(|stem| stem.to_str()),
        cwd,
        root,
    )
}

fn python_source_is_plot(source: &str, file_stem: Option<&str>, _cwd: &Path, _root: &Path) -> bool {
    let lower = source.to_ascii_lowercase();
    let stem_hint = file_stem.is_some_and(|stem| {
        let stem = stem.to_ascii_lowercase();
        ["plot", "chart", "figure", "visual", "graph"]
            .iter()
            .any(|keyword| stem.contains(keyword))
    });
    let plot_marker = [
        "matplotlib",
        "pyplot",
        "seaborn",
        "plotly",
        "bokeh",
        "altair",
        "pygal",
        "plotnine",
        "scienceplots",
        "savefig(",
        ".plot(",
        ".scatter(",
        "plt.",
        "imshow(",
        "boxplot",
        "violinplot",
        "histplot",
        "lineplot",
        "scatterplot",
        "subplots(",
    ]
    .iter()
    .any(|marker| lower.contains(marker));

    let dangerous = [
        "subprocess",
        "os.system",
        "os.popen",
        "os.spawn",
        "os.exec",
        "os.remove",
        "os.unlink",
        "os.rename",
        "shutil.rmtree",
        "shutil.move",
        "__import__",
        "ctypes",
        "socket",
        "requests",
        "urllib",
        "httpx",
        "aiohttp",
        "ftplib",
        "paramiko",
        "smtplib",
        "winreg",
        "os.environ",
        "os.getenv",
        "path.home(",
        "expanduser(",
        "eval(",
        "exec(",
    ]
    .iter()
    .any(|marker| lower.contains(marker));

    (plot_marker || stem_hint) && !dangerous && python_string_paths_stay_relative(source)
}

fn python_string_paths_stay_relative(source: &str) -> bool {
    let bytes = source.as_bytes();
    let mut index = 0usize;
    while index < bytes.len() {
        let quote = bytes[index];
        if quote != b'\'' && quote != b'"' {
            index += 1;
            continue;
        }
        let start = index + 1;
        index = start;
        while index < bytes.len() && bytes[index] != quote {
            if bytes[index] == b'\\' {
                index += 1;
            }
            index += 1;
        }
        if index >= bytes.len() {
            return false;
        }
        let literal = &source[start..index];
        if !python_literal_is_safe_path(literal) {
            return false;
        }
        index = index.saturating_add(1);
    }
    true
}

fn python_literal_is_safe_path(literal: &str) -> bool {
    let value = literal.trim();
    if value.contains("://")
        || value.contains("../")
        || value.contains("..\\")
        || value.starts_with('~')
    {
        return false;
    }
    let windows_drive = value.as_bytes().get(1) == Some(&b':')
        && value
            .as_bytes()
            .get(2)
            .is_some_and(|byte| matches!(byte, b'/' | b'\\'));
    !(value.starts_with('/') || value.starts_with('\\') || windows_drive)
}

fn plot_argument_stays_contained(argument: &str, cwd: &Path, root: &Path) -> bool {
    if argument.contains("://") || argument.contains("..\\") || argument.contains("../") {
        return false;
    }
    let candidate = if let Some((flag, value)) = argument.split_once('=') {
        if flag.starts_with('-') {
            value
        } else {
            argument
        }
    } else {
        argument
    };
    if is_unc_or_device_path(candidate) {
        return false;
    }
    if has_windows_drive_prefix(candidate) && !Path::new(candidate).is_absolute() {
        return false;
    }
    if candidate.starts_with('-') {
        return !candidate
            .chars()
            .any(|character| matches!(character, '/' | '\\'));
    }
    let path_like = Path::new(candidate).is_absolute()
        || candidate
            .chars()
            .any(|character| matches!(character, '/' | '\\'))
        || candidate.starts_with('.')
        || candidate.contains("..");
    !path_like || path_within_root(candidate, cwd, root).is_some()
}

fn has_windows_drive_prefix(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
}

fn is_unc_or_device_path(value: &str) -> bool {
    (value.starts_with(r"\\") && !value.starts_with(r"\\?\"))
        || (value.starts_with("//") && !value.starts_with("//?/"))
}

fn shell_inner_command(command: &[String]) -> Option<String> {
    let name = command_basename(command.first()?);
    if !matches!(
        name.as_str(),
        "sh" | "bash" | "zsh" | "dash" | "ksh" | "powershell" | "pwsh" | "cmd"
    ) {
        return None;
    }

    if name == "cmd" {
        let option_index = command
            .iter()
            .enumerate()
            .skip(1)
            .find(|(_, argument)| {
                argument.eq_ignore_ascii_case("/c") || argument.eq_ignore_ascii_case("/k")
            })
            .map(|(index, _)| index)?;
        return command.get(option_index + 1).cloned();
    }

    if matches!(name.as_str(), "powershell" | "pwsh") {
        let option_index = command
            .iter()
            .enumerate()
            .skip(1)
            .find(|(_, argument)| {
                argument.eq_ignore_ascii_case("-command") || argument.eq_ignore_ascii_case("-c")
            })
            .map(|(index, _)| index)?;
        return command.get(option_index + 1).cloned();
    }

    let option_index = command
        .iter()
        .enumerate()
        .skip(1)
        .find(|(_, argument)| {
            argument.as_str() == "-c"
                || (argument.starts_with('-')
                    && !argument.starts_with("--")
                    && argument[1..].contains('c'))
        })
        .map(|(index, _)| index)?;
    command.get(option_index + 1).cloned()
}

fn contains_shell_control(input: &str) -> bool {
    let mut characters = input.chars().peekable();
    let mut quote = None;

    while let Some(character) = characters.next() {
        match quote {
            Some('\'') => {
                if character == '\'' {
                    quote = None;
                }
            }
            Some('"') => match character {
                '"' => quote = None,
                '$' | '`' | '%' | '\n' | '\r' | '\0' => return true,
                '\\' if characters
                    .peek()
                    .is_some_and(|next| matches!(next, '\\' | '"' | '$' | '`')) =>
                {
                    characters.next();
                }
                _ => {}
            },
            None => match character {
                '\'' | '"' => quote = Some(character),
                '\\' => {
                    if characters
                        .peek()
                        .is_some_and(|next| matches!(next, '\\' | '\'' | '"' | ' ' | '\t'))
                    {
                        characters.next();
                    }
                }
                '|' | '&' | ';' | '<' | '>' | '\n' | '\r' | '\0' | '`' | '$' | '~' | '%' | '('
                | ')' | '{' | '}' | '!' => return true,
                _ => {}
            },
            _ => unreachable!(),
        }
    }

    quote.is_some()
}

fn tokenize_simple_command(input: &str) -> Option<Vec<String>> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut started = false;
    let mut quote = None;
    let mut characters = input.chars().peekable();

    while let Some(character) = characters.next() {
        match quote {
            Some('\'') => {
                if character == '\'' {
                    quote = None;
                } else {
                    current.push(character);
                }
            }
            Some('"') => match character {
                '"' => quote = None,
                '\\' => {
                    let next = characters.next()?;
                    if matches!(next, '\\' | '"' | '$' | '`') {
                        current.push(next);
                    } else {
                        current.push('\\');
                        current.push(next);
                    }
                }
                _ => current.push(character),
            },
            None => match character {
                '\'' | '"' => {
                    quote = Some(character);
                    started = true;
                }
                value if value.is_whitespace() => {
                    if started {
                        tokens.push(std::mem::take(&mut current));
                        started = false;
                    }
                }
                '\\' => {
                    started = true;
                    if characters
                        .peek()
                        .is_some_and(|next| matches!(next, '\\' | '\'' | '"' | ' ' | '\t'))
                    {
                        current.push(characters.next()?);
                    } else {
                        current.push('\\');
                    }
                }
                _ => {
                    current.push(character);
                    started = true;
                }
            },
            _ => unreachable!(),
        }
    }

    if quote.is_some() {
        return None;
    }
    if started {
        tokens.push(current);
    }
    if tokens.is_empty() {
        None
    } else {
        Some(tokens)
    }
}

fn command_basename(command: &str) -> String {
    let basename = command
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(command)
        .to_ascii_lowercase();
    basename
        .strip_suffix(".exe")
        .unwrap_or(&basename)
        .to_owned()
}

fn command_arguments_stay_contained(tokens: &[String], cwd: &Path, root: &Path) -> bool {
    tokens
        .iter()
        .skip(1)
        .all(|argument| plot_argument_stays_contained(argument, cwd, root))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[derive(Default)]
    struct RecordingSink {
        progress: StdMutex<Vec<ProgressPayload>>,
        deltas: StdMutex<Vec<DeltaPayload>>,
        approvals: StdMutex<Vec<ApprovalNeededPayload>>,
        errors: StdMutex<Vec<(String, String)>>,
    }

    impl EventSink for RecordingSink {
        fn emit_progress(&self, payload: ProgressPayload) {
            self.progress.lock().unwrap().push(payload);
        }

        fn emit_delta(&self, payload: DeltaPayload) {
            self.deltas.lock().unwrap().push(payload);
        }

        fn emit_approval_needed(&self, payload: ApprovalNeededPayload) {
            self.approvals.lock().unwrap().push(payload);
        }

        fn emit_friendly_error(&self, payload: FriendlyErrorPayload) {
            self.errors
                .lock()
                .unwrap()
                .push((payload.title, payload.message));
        }
    }

    struct TestWorkspace {
        root: PathBuf,
    }

    impl TestWorkspace {
        fn new() -> Self {
            let unique = format!(
                "scibento-test-{}-{}",
                std::process::id(),
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            );
            let root = std::env::temp_dir().join(unique);
            fs::create_dir_all(root.join("artifacts")).unwrap();
            fs::create_dir_all(root.join("data")).unwrap();
            fs::write(root.join("data").join("sample.csv"), "x,y\n1,2\n").unwrap();
            fs::write(
                root.join("plot.py"),
                "import matplotlib.pyplot as plt\nplt.plot([1, 2])\nplt.savefig('artifacts/out.png')\n",
            )
            .unwrap();
            Self {
                root: fs::canonicalize(root).unwrap(),
            }
        }

        fn thread(&self) -> ThreadContext {
            ThreadContext {
                id: "thread-1".into(),
                workspace_root: self.root.clone(),
                workspace_id: None,
                permission_mode: CodexPermissionMode::Default,
            }
        }
    }

    impl Drop for TestWorkspace {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    async fn next_frame(receiver: &mut mpsc::UnboundedReceiver<Outbound>) -> Value {
        let message = tokio::time::timeout(Duration::from_secs(2), receiver.recv())
            .await
            .expect("timed out waiting for an outbound frame")
            .expect("outbound channel closed");
        match message {
            Outbound::Frame(frame) => {
                serde_json::from_str(frame.trim()).expect("outbound frame should be JSON")
            }
            Outbound::Shutdown(_) => panic!("unexpected shutdown frame"),
        }
    }

    #[tokio::test]
    async fn complete_handshake_turn_flow_is_ordered() {
        let workspace = TestWorkspace::new();
        let sink = Arc::new(RecordingSink::default());
        let (outbound, mut receiver) = mpsc::unbounded_channel();
        let client = CodexClient::detached(outbound, sink.clone());

        let driver_client = client.clone();
        let root = workspace.root.clone();
        let driver = tokio::spawn(async move {
            driver_client.initialize().await.unwrap();
            let thread = driver_client
                .start_thread(
                    &root,
                    Some("session-test".into()),
                    CodexPermissionMode::Default,
                )
                .await
                .unwrap();
            driver_client
                .run_turn(
                    &thread,
                    &RunTurnRequest {
                        thread_id: None,
                        workspace_id: None,
                        project_path: None,
                        prompt: "生成箱线图".into(),
                        local_images: Vec::new(),
                        output_schema: Some(json!({"type": "object"})),
                        paper_context: None,
                        context_file: None,
                        permission_mode: CodexPermissionMode::Default,
                    },
                )
                .await
                .unwrap()
        });

        let initialize = next_frame(&mut receiver).await;
        assert_eq!(initialize["method"], "initialize");
        assert_eq!(
            initialize["params"]["capabilities"]["experimentalApi"],
            false
        );
        let initialize_id = initialize["id"].clone();
        client
            .handle_message(json!({
                "jsonrpc": "2.0",
                "id": initialize_id,
                "result": {"userAgent": "codex-test"}
            }))
            .await;

        let initialized = next_frame(&mut receiver).await;
        assert_eq!(
            initialized,
            json!({"jsonrpc": "2.0", "method": "initialized"})
        );

        let thread_start = next_frame(&mut receiver).await;
        assert_eq!(thread_start["method"], "thread/start");
        assert!(thread_start["params"].get("approvalPolicy").is_none());
        assert!(thread_start["params"].get("sandbox").is_none());
        let thread_start_id = thread_start["id"].clone();
        client
            .handle_message(json!({
                "jsonrpc": "2.0",
                "id": thread_start_id,
                "result": {
                    "thread": {
                        "id": "thread-123",
                        "cwd": workspace.root,
                    },
                    "cwd": workspace.root,
                }
            }))
            .await;

        let turn_start = next_frame(&mut receiver).await;
        assert_eq!(turn_start["method"], "turn/start");
        assert_eq!(turn_start["params"]["threadId"], "thread-123");
        assert!(turn_start["params"].get("approvalPolicy").is_none());
        assert!(turn_start["params"].get("cwd").is_none());
        assert_eq!(
            turn_start["params"]["outputSchema"],
            json!({"type": "object"})
        );
        assert_eq!(turn_start["params"]["input"][0]["type"], "text");
        assert_eq!(turn_start["params"]["input"][0]["text_elements"], json!([]));
        let turn_start_id = turn_start["id"].clone();
        client
            .handle_message(json!({
                "jsonrpc": "2.0",
                "id": turn_start_id,
                "result": {"turn": {"id": "turn-456"}}
            }))
            .await;

        client
            .handle_message(json!({
                "jsonrpc": "2.0",
                "method": "item/started",
                "params": {
                    "threadId": "thread-123",
                    "turnId": "turn-456",
                    "item": {"id": "item-1", "type": "commandExecution"}
                }
            }))
            .await;
        client
            .handle_message(json!({
                "jsonrpc": "2.0",
                "method": "item/agentMessage/delta",
                "params": {
                    "threadId": "thread-123",
                    "turnId": "turn-456",
                    "itemId": "item-2",
                    "delta": "正在生成"
                }
            }))
            .await;
        client
            .handle_message(json!({
                "jsonrpc": "2.0",
                "method": "turn/completed",
                "params": {
                    "threadId": "thread-123",
                    "turn": {"id": "turn-456", "status": "completed", "items": []}
                }
            }))
            .await;

        let outcome = driver.await.unwrap();
        assert_eq!(outcome.thread_id, "thread-123");
        assert_eq!(outcome.turn_id, "turn-456");
        assert_eq!(outcome.status, "completed");
        let progress = sink.progress.lock().unwrap();
        assert_eq!(progress.len(), 1);
        assert_eq!(progress[0].step_text, "Codex · commandExecution");
        assert_eq!(progress[0].thread_id.as_deref(), Some("thread-123"));
        assert_eq!(progress[0].workspace_id.as_deref(), Some("session-test"));
        let deltas = sink.deltas.lock().unwrap();
        assert_eq!(deltas.len(), 1);
        assert_eq!(deltas[0].delta, "正在生成");
        assert_eq!(deltas[0].kind, "assistant");
        assert_eq!(deltas[0].thread_id.as_deref(), Some("thread-123"));
        assert_eq!(deltas[0].workspace_id.as_deref(), Some("session-test"));
    }

    #[tokio::test]
    async fn read_inside_workspace_is_auto_approved() {
        let workspace = TestWorkspace::new();
        let sink = Arc::new(RecordingSink::default());
        let (outbound, mut receiver) = mpsc::unbounded_channel();
        let client = CodexClient::detached(outbound, sink.clone());
        client
            .threads
            .write()
            .await
            .insert("thread-1".into(), workspace.thread());

        let cwd = workspace.root.to_string_lossy();
        client
            .handle_message(json!({
                "jsonrpc": "2.0",
                "id": 77,
                "method": "item/commandExecution/requestApproval",
                "params": {
                    "kind": "command",
                    "threadId": "thread-1",
                    "turnId": "turn-1",
                    "itemId": "item-1",
                    "startedAtMs": 1,
                    "cwd": cwd,
                    "command": "cat data/sample.csv",
                    "commandActions": [{
                        "type": "read",
                        "path": workspace.root.join("data/sample.csv"),
                        "command": "cat data/sample.csv",
                        "name": "sample.csv"
                    }]
                }
            }))
            .await;

        assert_eq!(
            next_frame(&mut receiver).await,
            json!({
                "jsonrpc": "2.0",
                "id": 77,
                "result": {"decision": "accept"}
            })
        );
        assert!(sink.approvals.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn uv_plot_inside_workspace_is_auto_approved() {
        let workspace = TestWorkspace::new();
        let sink = Arc::new(RecordingSink::default());
        let (outbound, mut receiver) = mpsc::unbounded_channel();
        let client = CodexClient::detached(outbound, sink.clone());
        client
            .threads
            .write()
            .await
            .insert("thread-1".into(), workspaces_thread(&workspace));

        client
            .handle_message(json!({
                "jsonrpc": "2.0",
                "id": "approval-uuid",
                "method": "item/commandExecution/requestApproval",
                "params": {
                    "threadId": "thread-1",
                    "turnId": "turn-1",
                    "itemId": "item-1",
                    "startedAtMs": 1,
                    "cwd": workspace.root,
                    "command": "uv run python plot.py --out artifacts/result.png",
                    "commandActions": [{"type": "unknown", "command": "uv run python plot.py --out artifacts/result.png"}]
                }
            }))
            .await;

        assert_eq!(
            next_frame(&mut receiver).await["result"],
            json!({"decision": "accept"})
        );
        assert!(sink.approvals.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn read_only_permission_does_not_auto_approve_plot_writes() {
        let workspace = TestWorkspace::new();
        let sink = Arc::new(RecordingSink::default());
        let (outbound, mut receiver) = mpsc::unbounded_channel();
        let client = CodexClient::detached(outbound, sink.clone());
        let mut thread = workspaces_thread(&workspace);
        thread.permission_mode = CodexPermissionMode::ReadOnly;
        client
            .threads
            .write()
            .await
            .insert("thread-1".into(), thread);

        client
            .handle_message(json!({
                "jsonrpc": "2.0",
                "id": "approval-uuid",
                "method": "item/commandExecution/requestApproval",
                "params": {
                    "threadId": "thread-1",
                    "turnId": "turn-1",
                    "itemId": "item-1",
                    "startedAtMs": 1,
                    "cwd": workspace.root,
                    "command": "uv run python plot.py --out artifacts/result.png",
                    "commandActions": [{"type": "unknown", "command": "uv run python plot.py --out artifacts/result.png"}]
                }
            }))
            .await;

        assert!(receiver.try_recv().is_err());
        assert_eq!(sink.approvals.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn full_access_permission_auto_approves_server_requests() {
        let workspace = TestWorkspace::new();
        let sink = Arc::new(RecordingSink::default());
        let (outbound, mut receiver) = mpsc::unbounded_channel();
        let client = CodexClient::detached(outbound, sink.clone());
        let mut thread = workspaces_thread(&workspace);
        thread.permission_mode = CodexPermissionMode::DangerFullAccess;
        client
            .threads
            .write()
            .await
            .insert("thread-1".into(), thread);

        client
            .handle_message(json!({
                "jsonrpc": "2.0",
                "id": "approval-full",
                "method": "item/commandExecution/requestApproval",
                "params": {
                    "threadId": "thread-1",
                    "turnId": "turn-1",
                    "itemId": "item-1",
                    "startedAtMs": 1,
                    "cwd": workspace.root,
                    "command": "cat data/sample.csv > /tmp/outside.txt",
                    "commandActions": [{"type": "unknown", "command": "cat data/sample.csv > /tmp/outside.txt"}]
                }
            }))
            .await;

        assert_eq!(
            next_frame(&mut receiver).await["result"],
            json!({"decision": "accept"})
        );
        assert!(sink.approvals.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn unsafe_commands_wait_for_human_approval() {
        let workspace = TestWorkspace::new();
        let sink = Arc::new(RecordingSink::default());
        let (outbound, mut receiver) = mpsc::unbounded_channel();
        let client = CodexClient::detached(outbound, sink.clone());
        client
            .threads
            .write()
            .await
            .insert("thread-1".into(), workspaces_thread(&workspace));

        client
            .handle_message(json!({
                "jsonrpc": "2.0",
                "id": 91,
                "method": "item/commandExecution/requestApproval",
                "params": {
                    "threadId": "thread-1",
                    "turnId": "turn-1",
                    "itemId": "item-1",
                    "startedAtMs": 1,
                    "cwd": workspace.root,
                    "command": "cat data/sample.csv > /tmp/stolen.txt",
                    "commandActions": [{
                        "type": "read",
                        "path": workspace.root.join("data/sample.csv"),
                        "command": "cat data/sample.csv > /tmp/stolen.txt",
                        "name": "sample.csv"
                    }]
                }
            }))
            .await;

        assert!(receiver.try_recv().is_err());
        {
            let approvals = sink.approvals.lock().unwrap();
            assert_eq!(approvals.len(), 1);
            assert_eq!(approvals[0].request_id, "91");
            assert!(approvals[0].human_summary.contains("cat data/sample.csv"));
        }

        client.respond_approval("91", false).await.unwrap();
        assert_eq!(
            next_frame(&mut receiver).await,
            json!({
                "jsonrpc": "2.0",
                "id": 91,
                "result": {"decision": "decline"}
            })
        );
    }

    #[test]
    fn interceptor_rejects_escape_and_non_plot_python() {
        let workspace = TestWorkspace::new();
        let thread = workspace.thread();
        let cwd = &workspace.root;

        assert!(!command_string_is_uv_plot(
            "uv run python ../outside.py",
            cwd,
            &thread.workspace_root
        ));
        assert!(!command_string_is_uv_plot(
            "uv run python -c \"import os; os.system('whoami'); print('plot')\"",
            cwd,
            &thread.workspace_root
        ));
        assert!(command_string_is_uv_plot(
            "uv run python -c \"import matplotlib.pyplot as plt; plt.plot([1,2])\"",
            cwd,
            &thread.workspace_root
        ));
        assert!(!command_string_is_read_only(
            "cat ../outside.txt",
            cwd,
            &thread.workspace_root,
            None
        ));
        assert!(!command_string_is_read_only(
            "find . -delete",
            cwd,
            &thread.workspace_root,
            None
        ));
        assert!(!command_string_is_read_only(
            "cat C:outside.txt",
            cwd,
            &thread.workspace_root,
            None
        ));
        assert!(!command_string_is_read_only(
            "cat //server/share/outside.txt",
            cwd,
            &thread.workspace_root,
            None
        ));
        assert!(command_string_is_read_only(
            "cat data/sample.csv",
            cwd,
            &thread.workspace_root,
            None
        ));
        assert!(command_string_is_read_only(
            "bash -lc 'cat data/sample.csv'",
            cwd,
            &thread.workspace_root,
            None
        ));
        assert!(command_string_is_read_only(
            "powershell.exe -NoProfile -Command 'Get-Content data/sample.csv'",
            cwd,
            &thread.workspace_root,
            None
        ));
        assert!(command_string_is_uv_plot(
            "pwsh -NoProfile -Command 'uv run python plot.py'",
            cwd,
            &thread.workspace_root
        ));
    }

    #[test]
    fn permissions_read_request_is_auto_approved_but_write_is_not() {
        let workspace = TestWorkspace::new();
        let thread = workspace.thread();
        let cwd = workspace.root.to_string_lossy();
        let base = json!({
            "threadId": "thread-1",
            "turnId": "turn-1",
            "itemId": "item-1",
            "startedAtMs": 1,
            "cwd": cwd,
            "reason": "read input",
        });

        let mut read_request = base.clone();
        read_request["permissions"] = json!({
            "fileSystem": {
                "read": [workspace.root.join("data")],
                "write": []
            }
        });
        let response = auto_permissions_approval(&read_request, &thread).unwrap();
        assert_eq!(response["scope"], "turn");
        assert_eq!(response["permissions"], read_request["permissions"]);

        let mut project_root_request = base.clone();
        project_root_request["permissions"] = json!({
            "fileSystem": {
                "entries": [{
                    "access": "read",
                    "path": {
                        "type": "special",
                        "value": {"kind": "project_roots"}
                    }
                }]
            }
        });
        assert!(auto_permissions_approval(&project_root_request, &thread).is_some());

        let mut write_request = base;
        write_request["permissions"] = json!({
            "fileSystem": {
                "read": [workspace.root.join("data")],
                "write": [workspace.root.join("artifacts")]
            }
        });
        assert!(auto_permissions_approval(&write_request, &thread).is_none());
    }

    #[tokio::test]
    async fn legacy_exec_approval_uses_legacy_decision_shape() {
        let workspace = TestWorkspace::new();
        let sink = Arc::new(RecordingSink::default());
        let (outbound, mut receiver) = mpsc::unbounded_channel();
        let client = CodexClient::detached(outbound, sink.clone());
        client
            .threads
            .write()
            .await
            .insert("thread-1".into(), workspaces_thread(&workspace));

        client
            .handle_message(json!({
                "jsonrpc": "2.0",
                "id": 5,
                "method": "execCommandApproval",
                "params": {
                    "conversationId": "thread-1",
                    "callId": "call-1",
                    "approvalId": null,
                    "command": ["cat", workspace.root.join("data/sample.csv")],
                    "cwd": workspace.root,
                    "reason": null,
                    "parsedCmd": [{
                        "type": "read",
                        "cmd": "cat data/sample.csv",
                        "name": "sample.csv",
                        "path": workspace.root.join("data/sample.csv")
                    }]
                }
            }))
            .await;

        assert_eq!(
            next_frame(&mut receiver).await["result"],
            json!({"decision": "approved"})
        );
    }

    #[test]
    fn paper_context_is_composed_before_the_user_question() {
        let prompt = compose_user_prompt(
            "解释这篇论文的方法",
            Some("# Attention Is All You Need\n\n## Page 2\n\nSelf-attention"),
        );

        assert!(prompt.starts_with("<paper_context>"));
        assert!(prompt.contains("Self-attention"));
        assert!(prompt.contains("<user_question>\n解释这篇论文的方法\n</user_question>"));
    }

    #[test]
    fn context_file_is_confined_to_the_thread_workspace() {
        let workspace = TestWorkspace::new();
        let thread = workspace.thread();
        let mention = prepare_context_file(
            &thread,
            &PaperContextFile {
                name: "paper.md".into(),
                content: "# Full paper context".into(),
            },
        )
        .unwrap();

        assert_eq!(mention["type"], "mention");
        assert_eq!(mention["name"], "paper.md");
        assert_eq!(
            fs::read_to_string(workspace.root.join("paper.md")).unwrap(),
            "# Full paper context"
        );
        assert!(
            prepare_context_file(
                &thread,
                &PaperContextFile {
                    name: "../escape.md".into(),
                    content: "no".into(),
                }
            )
            .is_err()
        );
    }

    fn workspaces_thread(workspace: &TestWorkspace) -> ThreadContext {
        workspace.thread()
    }

    #[test]
    fn runtime_config_validates_relay_credentials_and_url() {
        let normalized = normalize_runtime_config(CodexRuntimeConfig {
            relay_base_url: "  HTTPS://relay.example.com/v1  ".into(),
            relay_api_key: "  sk-test  ".into(),
            relay_model: "  gpt-5-codex  ".into(),
        })
        .unwrap();
        assert_eq!(normalized.relay_base_url, "HTTPS://relay.example.com/v1");
        assert_eq!(normalized.relay_api_key, "sk-test");
        assert_eq!(normalized.relay_model, "gpt-5-codex");

        assert!(
            normalize_runtime_config(CodexRuntimeConfig {
                relay_base_url: "https://relay.example.com/v1".into(),
                ..Default::default()
            })
            .is_err()
        );
        assert!(
            normalize_runtime_config(CodexRuntimeConfig {
                relay_api_key: "sk-test".into(),
                ..Default::default()
            })
            .is_err()
        );
        assert!(
            normalize_runtime_config(CodexRuntimeConfig {
                relay_base_url: "ftp://relay.example.com/v1".into(),
                relay_api_key: "sk-test".into(),
                ..Default::default()
            })
            .is_err()
        );
        assert!(
            normalize_runtime_config(CodexRuntimeConfig {
                relay_base_url: "https://user:pass@relay.example.com/v1".into(),
                relay_api_key: "sk-test".into(),
                ..Default::default()
            })
            .is_err()
        );

        let redacted = normalize_runtime_config(CodexRuntimeConfig {
            relay_base_url: "https://relay.example.com/v1?token=secret".into(),
            relay_api_key: "sk-test".into(),
            ..Default::default()
        })
        .unwrap();
        assert_eq!(redacted.summary(), "中转站 https://relay.example.com/v1");
    }

    #[test]
    fn runtime_config_writes_codex_provider_without_embedding_api_key() {
        let workspace = TestWorkspace::new();
        let config = normalize_runtime_config(CodexRuntimeConfig {
            relay_base_url: "https://relay.example.com/v1".into(),
            relay_api_key: "sk-secret-value".into(),
            relay_model: "gpt-5-codex".into(),
        })
        .unwrap();

        write_runtime_config_files(&workspace.root, &config).unwrap();

        let codex_config = fs::read_to_string(workspace.root.join("config.toml")).unwrap();
        assert!(codex_config.contains("model_provider = \"scibento_relay\""));
        assert!(codex_config.contains("model = \"gpt-5-codex\""));
        assert!(codex_config.contains("base_url = \"https://relay.example.com/v1\""));
        assert!(codex_config.contains("env_key = \"SCIBENTO_RELAY_API_KEY\""));
        assert!(codex_config.contains("wire_api = \"responses\""));
        assert!(!codex_config.contains("sk-secret-value"));
        assert_eq!(load_runtime_config(&workspace.root), config);

        let cleared = normalize_runtime_config(CodexRuntimeConfig::default()).unwrap();
        write_runtime_config_files(&workspace.root, &cleared).unwrap();
        assert!(!workspace.root.join("config.toml").exists());
        assert!(!workspace.root.join("scibento_runtime.json").exists());
        assert_eq!(load_runtime_config(&workspace.root), cleared);
    }

    #[test]
    fn model_only_configuration_keeps_chatgpt_provider() {
        let config = normalize_runtime_config(CodexRuntimeConfig {
            relay_model: "gpt-5.2".into(),
            ..Default::default()
        })
        .unwrap();
        let rendered = render_codex_config(&config).unwrap().unwrap();
        assert_eq!(rendered, "model = \"gpt-5.2\"\n");
        assert_eq!(config.summary(), "ChatGPT 登录，模型 gpt-5.2");
    }

    #[test]
    fn native_permission_modes_map_to_codex_protocol_fields() {
        let mut default_params = Map::new();
        apply_thread_permission(&mut default_params, CodexPermissionMode::Default);
        assert!(default_params.is_empty());

        let mut read_only = Map::new();
        apply_thread_permission(&mut read_only, CodexPermissionMode::ReadOnly);
        assert_eq!(read_only["approvalPolicy"], json!("on-request"));
        assert!(read_only.get("approvalsReviewer").is_none());
        assert_eq!(read_only["sandbox"], json!("read-only"));

        let mut workspace = Map::new();
        apply_thread_permission(&mut workspace, CodexPermissionMode::Workspace);
        assert_eq!(workspace["sandbox"], json!("workspace-write"));

        let mut full_access = Map::new();
        apply_thread_permission(&mut full_access, CodexPermissionMode::DangerFullAccess);
        assert_eq!(full_access["approvalPolicy"], json!("never"));
        assert_eq!(full_access["sandbox"], json!("danger-full-access"));

        let thread = ThreadContext {
            id: "thread-permission".into(),
            workspace_root: PathBuf::from("D:/project"),
            workspace_id: None,
            permission_mode: CodexPermissionMode::Workspace,
        };
        let mut turn_workspace = Map::new();
        apply_turn_permission(&mut turn_workspace, &thread, CodexPermissionMode::Workspace)
            .unwrap();
        assert_eq!(
            turn_workspace["sandboxPolicy"]["type"],
            json!("workspaceWrite")
        );
        assert_eq!(
            turn_workspace["sandboxPolicy"]["writableRoots"][0],
            json!("D:/project")
        );

        let mut turn_full = Map::new();
        apply_turn_permission(
            &mut turn_full,
            &thread,
            CodexPermissionMode::DangerFullAccess,
        )
        .unwrap();
        assert_eq!(
            turn_full["sandboxPolicy"],
            json!({"type": "dangerFullAccess"})
        );
        assert_eq!(turn_full["approvalPolicy"], json!("never"));
    }
}
