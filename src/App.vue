<script setup lang="ts">
import {
  computed,
  defineAsyncComponent,
  nextTick,
  onMounted,
  onUnmounted,
  ref,
  type Component,
} from "vue";
import { invoke } from "@tauri-apps/api/core";
import { emit, listen, type UnlistenFn } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import {
  ArrowUp,
  Blocks,
  BookOpen,
  ChartColumn,
  ChartLine,
  Check,
  ChevronDown,
  ChevronLeft,
  ChevronRight,
  CircleAlert,
  Copy,
  FilePenLine,
  FolderOpen,
  Info,
  LoaderCircle,
  Mail,
  MessageSquareText,
  Minus,
  Monitor,
  NotebookPen,
  PanelLeft,
  PanelRight,
  PenLine,
  Plus,
  Presentation,
  Search,
  Settings,
  ShieldCheck,
  Square,
  SquareTerminal,
  Users,
  X,
} from "lucide-vue-next";
import { Button } from "@/components/ui/button";
import CodexWorkspace from "./features/codex/CodexWorkspace.vue";
import SettingsDialog from "./components/SettingsDialog.vue";
import { initAppearance } from "./composables/useAppearance";
const PaperWorkspace = defineAsyncComponent(
  () => import("./features/paper-reader/PaperWorkspace.vue"),
);
const LatexWorkspace = defineAsyncComponent(
  () => import("./features/latex/LatexWorkspace.vue"),
);
const PresentationWorkspace = defineAsyncComponent(
  () => import("./features/presentation/PresentationWorkspace.vue"),
);

interface ProgressPayload {
  step_text: string;
  thread_id?: string | null;
  workspace_id?: string | null;
}

interface DeltaPayload {
  delta: string;
  kind: string;
  thread_id?: string | null;
  workspace_id?: string | null;
}

interface ApprovalNeededPayload {
  request_id: string;
  human_summary: string;
  thread_id?: string | null;
  workspace_id?: string | null;
}

interface FriendlyErrorPayload {
  title: string;
  message: string;
  support_hint: string;
  thread_id?: string | null;
  workspace_id?: string | null;
}

interface TurnOutcome {
  threadId: string;
  turnId: string;
  status: string;
  completed: unknown;
}

interface ApprovalItem {
  requestId: string;
  humanSummary: string;
  busy: boolean;
  sessionId?: string;
  threadId?: string | null;
}

type ModeId =
  | "codex"
  | "paper"
  | "analysis"
  | "notebook"
  | "writing"
  | "slides"
  | "charts"
  | "mail"
  | "collab"
  | "plugins";

type CodexPermissionMode =
  | "default"
  | "read-only"
  | "workspace"
  | "danger-full-access";

interface ModeItem {
  id: ModeId;
  label: string;
  question: string;
  placeholder: string;
  action: string;
  icon: Component;
}

type EventKind =
  | "user"
  | "assistant"
  | "progress"
  | "system"
  | "complete"
  | "error";

interface LogEntry {
  id: number;
  kind: EventKind;
  message: string;
  time: string;
}

interface SessionItem {
  id: string;
  modeId: ModeId;
  title: string;
  threadId: string | null;
  turnId: string | null;
  status: "idle" | "running" | "completed" | "error";
  streamEventId: number | null;
  events: LogEntry[];
}

const modes: ModeItem[] = [
  {
    id: "codex",
    label: "Codex",
    question: "想让 Codex 做什么？",
    placeholder: "描述任务、上下文与期望输出，Codex 会在工作区中执行",
    action: "交给 Codex",
    icon: SquareTerminal,
  },
  {
    id: "paper",
    label: "读论文",
    question: "想读懂哪篇论文？",
    placeholder: "粘贴论文内容或概括研究问题，提炼方法与结论",
    action: "开始阅读",
    icon: BookOpen,
  },
  {
    id: "analysis",
    label: "数据分析",
    question: "想分析哪组数据？",
    placeholder: "描述数据结构、变量和分析目标，生成分析方案",
    action: "生成分析方案",
    icon: ChartColumn,
  },
  {
    id: "notebook",
    label: "本子写作",
    question: "想推进哪部分本子？",
    placeholder: "说明研究背景、核心假说和章节目标，生成本子草稿",
    action: "开始写作",
    icon: NotebookPen,
  },
  {
    id: "writing",
    label: "论文写作",
    question: "正在写哪篇论文？",
    placeholder: "在 LaTeX 工作区中编辑、编译并预览论文",
    action: "开始写作",
    icon: FilePenLine,
  },
  {
    id: "slides",
    label: "PPT 与海报",
    question: "想制作什么演示？",
    placeholder: "描述汇报主题、受众和页数，生成演示结构",
    action: "生成大纲",
    icon: Presentation,
  },
  {
    id: "charts",
    label: "数据与图表",
    question: "想绘制什么图表？",
    placeholder: "描述数据、变量和图表目标，生成高分辨率图表",
    action: "生成图表",
    icon: ChartLine,
  },
  {
    id: "mail",
    label: "邮件",
    question: "想撰写哪封邮件？",
    placeholder: "说明收件人、沟通目的和语气，生成邮件草稿",
    action: "生成邮件",
    icon: Mail,
  },
  {
    id: "collab",
    label: "共创",
    question: "想一起推进什么想法？",
    placeholder: "描述需要讨论的问题和已有思路，开始共创",
    action: "开始共创",
    icon: Users,
  },
  {
    id: "plugins",
    label: "插件",
    question: "想启用什么能力？",
    placeholder: "描述需要扩展的工作流或工具能力",
    action: "查找能力",
    icon: Blocks,
  },
];

const availableModeIds = new Set<ModeId>(["codex", "paper", "writing", "slides"]);

function isModeAvailable(modeId: ModeId): boolean {
  return availableModeIds.has(modeId);
}

const desktopRuntime = "__TAURI_INTERNALS__" in window;
const promptElement = ref<HTMLTextAreaElement | null>(null);
const codexWorkspace = ref<InstanceType<typeof CodexWorkspace> | null>(null);
const searchInput = ref<HTMLInputElement | null>(null);
const prompt = ref("");
const selectedProjectPath = ref(
  window.localStorage.getItem("scibento.codexProject") ?? "",
);
const runtimeReady = ref(false);
const statusText = ref(desktopRuntime ? "桥接待命" : "桌面核心");
const approvals = ref<ApprovalItem[]>([]);
const inspectorTab = ref<"approval" | "session">("approval");
const inspectorVisible = ref(false);
const sidebarVisible = ref(true);
const searchOpen = ref(false);
const searchQuery = ref("");
const projectExpanded = ref(true);
const quickMenuOpen = ref(false);
const settingsOpen = ref(false);
const isMaximized = ref(false);
const activeModeId = ref<ModeId>("codex");
const savedPermissionMode = window.localStorage.getItem(
  "scibento.codexPermissionMode",
);
const codexPermissionMode = ref<CodexPermissionMode>(
  ["default", "read-only", "workspace", "danger-full-access"].includes(
    savedPermissionMode ?? "",
  )
    ? (savedPermissionMode as CodexPermissionMode)
    : "default",
);
let nextEventId = 1;
let nextSessionId = 1;
let appWindow: ReturnType<typeof getCurrentWindow> | null = null;
const sessions = ref<SessionItem[]>([createSession("codex")]);
const activeSessionId = ref(sessions.value[0].id);
const unlisteners: UnlistenFn[] = [];

const activeMode = computed(
  () => modes.find((mode) => mode.id === activeModeId.value) ?? modes[0],
);
const activeSession = computed(
  () => sessions.value.find((session) => session.id === activeSessionId.value) ?? sessions.value[0],
);
const activePermissionMode = computed<CodexPermissionMode>({
  get: () => codexPermissionMode.value,
  set: (value) => {
    codexPermissionMode.value = value;
    window.localStorage.setItem("scibento.codexPermissionMode", value);
  },
});
const running = computed(() => activeSession.value.status === "running");
const anySessionRunning = computed(() =>
  sessions.value.some((session) => session.status === "running"),
);
const canRun = computed(() => prompt.value.trim().length > 0 && !running.value);
const pendingApprovalCount = computed(() => approvals.value.length);
const currentSessionIndex = computed(() =>
  sessions.value.findIndex((session) => session.id === activeSessionId.value),
);
const canNavigateBack = computed(
  () => currentSessionIndex.value < sessions.value.length - 1,
);
const canNavigateForward = computed(
  () => currentSessionIndex.value > 0,
);
const filteredSessions = computed(() => {
  const query = searchQuery.value.trim().toLowerCase();
  if (!query) {
    return sessions.value;
  }
  return sessions.value.filter(
    (session) =>
      session.title.toLowerCase().includes(query) ||
      sessionStatusLabel(session.status).toLowerCase().includes(query),
  );
});

function routeSessionMode(modeId: ModeId): ModeId {
  return modeId === "paper" || modeId === "writing" || modeId === "slides"
    ? "codex"
    : modeId;
}

function createSession(modeId: ModeId = "codex"): SessionItem {
  const id = `session-${Date.now()}-${nextSessionId++}`;
  return {
    id,
    modeId: routeSessionMode(modeId),
    title: "新会话",
    threadId: null,
    turnId: null,
    status: "idle",
    streamEventId: null,
    events: [],
  };
}

function timeLabel(): string {
  return new Date().toLocaleTimeString("zh-CN", {
    hour: "2-digit",
    minute: "2-digit",
    hour12: false,
  });
}

function errorMessage(error: unknown): string {
  if (typeof error === "string") {
    return error;
  }
  if (
    typeof error === "object" &&
    error !== null &&
    "message" in error &&
    typeof error.message === "string"
  ) {
    return error.message;
  }
  return "操作未能完成";
}

function errorCode(error: unknown): string | null {
  if (
    typeof error === "object" &&
    error !== null &&
    "code" in error &&
    typeof error.code === "string"
  ) {
    return error.code;
  }
  return null;
}

function shortId(value: string | null): string {
  return value ? value.slice(0, 8) : "—";
}

function sessionStatusLabel(status: SessionItem["status"]): string {
  const labels: Record<SessionItem["status"], string> = {
    idle: "待命",
    running: "运行中",
    completed: "已完成",
    error: "未完成",
  };
  return labels[status];
}

function appendEvent(
  session: SessionItem,
  kind: EventKind,
  message: string,
) {
  session.events.push({
    id: nextEventId++,
    kind,
    message,
    time: timeLabel(),
  });
  if (session.id === activeSessionId.value) {
    void nextTick(() => {
      document
        .querySelectorAll<HTMLElement>(".event-stream, .codex-event-stream")
        .forEach((stream) => {
          stream.scrollTop = stream.scrollHeight;
        });
    });
  }
}

function addEvent(kind: EventKind, message: string) {
  appendEvent(activeSession.value, kind, message);
}

function appendAssistantDelta(session: SessionItem, delta: string) {
  if (session.status !== "running") {
    return;
  }
  if (session.streamEventId !== null) {
    const existing = session.events.find(
      (event) => event.id === session.streamEventId,
    );
    if (existing) {
      existing.message += delta;
      if (session.id === activeSessionId.value) {
        void nextTick(() => {
          document
            .querySelectorAll<HTMLElement>(".codex-event-stream")
            .forEach((stream) => {
              stream.scrollTop = stream.scrollHeight;
            });
        });
      }
      return;
    }
  }
  const id = nextEventId++;
  session.streamEventId = id;
  session.events.push({
    id,
    kind: "assistant",
    message: delta,
    time: timeLabel(),
  });
}

function finishAssistantStream(
  session: SessionItem,
  messages: string[],
) {
  if (session.streamEventId === null) {
    for (const message of messages) {
      appendEvent(session, "assistant", message);
    }
    return;
  }
  const streamed = session.events.find(
    (event) => event.id === session.streamEventId,
  );
  session.streamEventId = null;
  if (!messages.length || !streamed) {
    return;
  }
  streamed.message = messages[0];
  for (const message of messages.slice(1)) {
    appendEvent(session, "assistant", message);
  }
}

function sessionForThread(threadId?: string | null): SessionItem | null {
  if (!threadId) {
    return null;
  }
  const existing = sessions.value.find((session) => session.threadId === threadId);
  if (existing) {
    return existing;
  }
  const pending = sessions.value.filter(
    (session) => session.status === "running" && !session.threadId,
  );
  if (pending.length !== 1) {
    return null;
  }
  pending[0].threadId = threadId;
  return pending[0];
}

function eventSession(
  workspaceId?: string | null,
  threadId?: string | null,
): SessionItem | null {
  if (workspaceId) {
    const target = sessions.value.find((session) => session.id === workspaceId);
    if (!target) {
      return null;
    }
    if (threadId && !target.threadId) {
      target.threadId = threadId;
    }
    return target;
  }
  if (threadId) {
    return sessionForThread(threadId);
  }
  if (activeSession.value.status === "running") {
    return activeSession.value;
  }
  const pending = sessions.value.filter((session) => session.status === "running");
  return pending.length === 1 ? pending[0] : null;
}

function eventIcon(kind: EventKind): Component {
  const icons: Record<EventKind, Component> = {
    user: PenLine,
    assistant: MessageSquareText,
    progress: ChartLine,
    system: SquareTerminal,
    complete: Check,
    error: CircleAlert,
  };
  return icons[kind];
}

async function syncMaximizedState() {
  if (!appWindow) {
    return;
  }
  try {
    isMaximized.value = await appWindow.isMaximized();
  } catch {
    isMaximized.value = false;
  }
}

async function minimizeWindow() {
  if (!appWindow) {
    return;
  }
  try {
    await appWindow.minimize();
  } catch (error) {
    addEvent("error", errorMessage(error));
  }
}

async function toggleMaximizeWindow() {
  if (!appWindow) {
    return;
  }
  try {
    await appWindow.toggleMaximize();
    await syncMaximizedState();
  } catch (error) {
    addEvent("error", errorMessage(error));
  }
}

async function closeWindow() {
  if (!appWindow) {
    return;
  }
  try {
    await appWindow.close();
  } catch (error) {
    addEvent("error", errorMessage(error));
  }
}

async function registerEvents(): Promise<void> {
  if (!desktopRuntime) {
    return;
  }

  unlisteners.push(
    await listen<ProgressPayload>("turn:progress", (event) => {
      const step = event.payload.step_text;
      const target = eventSession(
        event.payload.workspace_id,
        event.payload.thread_id,
      );
      if (!target) {
        return;
      }
      appendEvent(target, "progress", step);
      if (target.id === activeSessionId.value) {
        statusText.value = step;
      }
    }),
    await listen<DeltaPayload>("turn:delta", (event) => {
      if (event.payload.kind !== "assistant") {
        return;
      }
      const target = eventSession(
        event.payload.workspace_id,
        event.payload.thread_id,
      );
      if (target) {
        appendAssistantDelta(target, event.payload.delta);
      }
    }),
    await listen<ApprovalNeededPayload>("turn:approval_needed", (event) => {
      const target =
        eventSession(
          event.payload.workspace_id,
          event.payload.thread_id,
        ) ??
        (event.payload.thread_id ? null : activeSession.value);
      const approval: ApprovalItem = {
        requestId: event.payload.request_id,
        humanSummary: event.payload.human_summary,
        busy: false,
        sessionId: target?.id,
        threadId: event.payload.thread_id,
      };
      approvals.value = [
        approval,
        ...approvals.value.filter((item) => item.requestId !== approval.requestId),
      ];
      inspectorTab.value = "approval";
      inspectorVisible.value = true;
      if (target?.id === activeSessionId.value) {
        statusText.value = "等待审批";
      }
      if (target) {
        appendEvent(target, "system", approval.humanSummary);
      }
    }),
    await listen<FriendlyErrorPayload>("turn:friendly_error", (event) => {
      const error = event.payload;
      const target =
        eventSession(error.workspace_id, error.thread_id) ??
        (error.thread_id ? null : activeSession.value);
      if (!target) {
        return;
      }
      if (target.id === activeSessionId.value) {
        statusText.value = error.title;
      }
      appendEvent(target, "error", `${error.title}：${error.message}`);
    }),
    await listen("menu:new_session", () => {
      newSession();
    }),
    await listen("menu:toggle_inspector", () => {
      inspectorVisible.value = !inspectorVisible.value;
    }),
  );
  runtimeReady.value = true;
}

function handleWindowKeydown(event: KeyboardEvent) {
  const shortcut = event.ctrlKey || event.metaKey;
  const key = event.key.toLowerCase();
  if (shortcut && key === "n") {
    event.preventDefault();
    newSession();
    return;
  }
  if (shortcut && key === "o") {
    event.preventDefault();
    if (desktopRuntime) {
      void emit("menu:open_pdf");
    }
    return;
  }
  if (shortcut && event.shiftKey && key === "i") {
    event.preventDefault();
    toggleInspector();
    return;
  }
  if (event.key === "Escape") {
    quickMenuOpen.value = false;
    if (inspectorVisible.value) {
      inspectorVisible.value = false;
    } else if (searchOpen.value) {
      searchOpen.value = false;
    }
  }
}

onMounted(() => {
  initAppearance();
  window.addEventListener("keydown", handleWindowKeydown);
  if (desktopRuntime) {
    appWindow = getCurrentWindow();
    void syncMaximizedState();
    void appWindow
      .onResized(() => {
        void syncMaximizedState();
      })
      .then((unlisten) => unlisteners.push(unlisten))
      .catch((error: unknown) => addEvent("error", errorMessage(error)));
  }
  void registerEvents().catch((error: unknown) => {
    addEvent("error", errorMessage(error));
  });
});

onUnmounted(() => {
  window.removeEventListener("keydown", handleWindowKeydown);
  appWindow = null;
  for (const unlisten of unlisteners) {
    unlisten();
  }
});

function toggleSearch() {
  searchOpen.value = !searchOpen.value;
  if (!searchOpen.value) {
    searchQuery.value = "";
    return;
  }
  void nextTick(() => searchInput.value?.focus());
}

function selectSession(session: SessionItem) {
  if (
    session.id === activeSessionId.value &&
    activeModeId.value === session.modeId
  ) {
    return;
  }
  activeSessionId.value = session.id;
  activeModeId.value = session.modeId;
  prompt.value = "";
  quickMenuOpen.value = false;
  statusText.value = sessionStatusLabel(session.status);
  focusActiveComposer();
}

function navigateSessions(offset: number) {
  const target = sessions.value[currentSessionIndex.value + offset];
  if (target) {
    selectSession(target);
  }
}

function newSession() {
  const session = createSession(routeSessionMode(activeModeId.value));
  sessions.value.unshift(session);
  activeSessionId.value = session.id;
  activeModeId.value = session.modeId;
  prompt.value = "";
  searchQuery.value = "";
  projectExpanded.value = true;
  quickMenuOpen.value = false;
  statusText.value = "桥接待命";
  focusActiveComposer();
}

function showSessionDetails() {
  inspectorTab.value = "session";
  inspectorVisible.value = true;
  quickMenuOpen.value = false;
}

function toggleInspector() {
  inspectorVisible.value = !inspectorVisible.value;
}

function focusActiveComposer() {
  void nextTick(() => {
    if (activeModeId.value === "codex") {
      codexWorkspace.value?.focus();
    } else {
      promptElement.value?.focus();
    }
  });
}

function chooseMode(mode: ModeItem) {
  if (!isModeAvailable(mode.id)) {
    return;
  }
  quickMenuOpen.value = false;
  if (mode.id === "paper" || mode.id === "writing" || mode.id === "slides") {
    activeModeId.value = mode.id;
    return;
  }
  if (activeSession.value.modeId === mode.id) {
    activeModeId.value = mode.id;
    statusText.value = sessionStatusLabel(activeSession.value.status);
    focusActiveComposer();
    return;
  }
  activeModeId.value = mode.id;
  const matching = sessions.value.find((session) => session.modeId === mode.id);
  if (matching) {
    activeSessionId.value = matching.id;
    prompt.value = "";
    statusText.value = sessionStatusLabel(matching.status);
  } else {
    const session = createSession(mode.id);
    sessions.value.unshift(session);
    activeSessionId.value = session.id;
    prompt.value = "";
    statusText.value = "桥接待命";
  }
  focusActiveComposer();
}

function chooseModeById(event: Event) {
  const mode = modes.find(
    (item) => item.id === (event.target as HTMLSelectElement).value,
  );
  if (mode) {
    chooseMode(mode);
  }
}

function handleCodexProjectChange(path: string) {
  const nextPath = path.trim();
  const changed = nextPath !== selectedProjectPath.value;
  selectedProjectPath.value = nextPath;
  if (nextPath) {
    window.localStorage.setItem("scibento.codexProject", nextPath);
  } else {
    window.localStorage.removeItem("scibento.codexProject");
  }
  if (
    changed &&
    activeModeId.value === "codex" &&
    !running.value &&
    (activeSession.value.threadId || activeSession.value.events.length)
  ) {
    newSession();
  }
}

function nativeAssistantMessages(outcome: TurnOutcome): string[] {
  const completed = outcome.completed as
    | { turn?: { items?: unknown }; items?: unknown }
    | null;
  const items = completed?.turn?.items ?? completed?.items;
  if (!Array.isArray(items)) {
    return [];
  }
  return items.flatMap((item) => {
    if (
      typeof item === "object" &&
      item !== null &&
      "type" in item &&
      item.type === "agentMessage" &&
      "text" in item &&
      typeof item.text === "string" &&
      item.text.trim()
    ) {
      return [item.text];
    }
    return [];
  });
}

async function runTurn() {
  const session = activeSession.value;
  const rawPrompt = prompt.value;
  const displayText = rawPrompt.trim();
  const projectPath = selectedProjectPath.value || null;
  if (!displayText || session.status === "running") {
    return;
  }

  quickMenuOpen.value = false;
  session.status = "running";
  session.streamEventId = null;
  if (session.title === "新会话") {
    session.title =
      displayText.length > 22 ? `${displayText.slice(0, 22)}…` : displayText;
  }
  if (activeSessionId.value === session.id) {
    statusText.value = "正在连接 Codex…";
  }
  appendEvent(session, "user", rawPrompt);
  prompt.value = "";

  try {
    let outcome: TurnOutcome;
    try {
      outcome = await invoke<TurnOutcome>("run_codex_turn", {
        request: {
          threadId: session.threadId,
          workspaceId: session.id,
          projectPath,
          prompt: rawPrompt,
          permissionMode: codexPermissionMode.value,
        },
      });
    } catch (error) {
      if (!session.threadId || errorCode(error) !== "thread_not_found") {
        throw error;
      }
      // A runtime config change restarts the isolated sidecar, so continue in a fresh thread.
      session.threadId = null;
      outcome = await invoke<TurnOutcome>("run_codex_turn", {
        request: {
          threadId: null,
          workspaceId: session.id,
          projectPath,
          prompt: rawPrompt,
          permissionMode: codexPermissionMode.value,
        },
      });
    }
    session.threadId = outcome.threadId;
    session.turnId = outcome.turnId;
    session.status = outcome.status === "completed" ? "completed" : "error";
    if (activeSessionId.value === session.id) {
      statusText.value =
        outcome.status === "completed" ? "本轮任务已完成" : `本轮状态：${outcome.status}`;
    }
    finishAssistantStream(session, nativeAssistantMessages(outcome));
    appendEvent(
      session,
      outcome.status === "completed" ? "complete" : "error",
      `回合 ${shortId(outcome.turnId)} · ${outcome.status}`,
    );
  } catch (error) {
    session.status = "error";
    session.streamEventId = null;
    if (activeSessionId.value === session.id) {
      statusText.value = "任务未启动";
    }
    appendEvent(session, "error", errorMessage(error));
  } finally {
    if (
      activeSessionId.value === session.id &&
      activeModeId.value === session.modeId
    ) {
      focusActiveComposer();
    }
  }
}

async function decide(approval: ApprovalItem, approved: boolean) {
  if (approval.busy) {
    return;
  }
  approval.busy = true;
  try {
    await invoke("respond_approval", {
      requestId: approval.requestId,
      approved,
    });
    approvals.value = approvals.value.filter(
      (item) => item.requestId !== approval.requestId,
    );
    const target = sessions.value.find(
      (session) => session.id === approval.sessionId,
    );
    if (target?.id === activeSessionId.value) {
      statusText.value =
        target.status === "running" ? "继续执行任务" : "审批已提交";
    }
    appendEvent(
      target ?? activeSession.value,
      "system",
      approved ? "已允许该操作" : "已拒绝该操作",
    );
  } catch (error) {
    approval.busy = false;
    const target =
      sessions.value.find((session) => session.id === approval.sessionId) ??
      activeSession.value;
    appendEvent(target, "error", errorMessage(error));
  }
}
</script>

<template>
  <div class="app-shell" :class="{ 'sidebar-collapsed': !sidebarVisible }">
    <header class="window-topbar" data-tauri-drag-region="deep">
      <div class="window-brand">
        <strong class="window-wordmark">SciBento</strong>
      </div>
      <Button
        variant="ghost"
        size="icon-sm"
        type="button"
        class="topbar-icon-button"
        :aria-label="searchOpen ? '关闭搜索' : '搜索会话'"
        :title="searchOpen ? '关闭搜索' : '搜索会话'"
        :aria-expanded="searchOpen"
        @click="toggleSearch"
      >
        <Search :size="15" aria-hidden="true" />
      </Button>
      <div class="window-drag-space"></div>
      <div class="window-controls">
        <Button
          variant="ghost"
          size="icon"
          type="button"
          class="window-control"
          aria-label="最小化"
          title="最小化"
          @click="minimizeWindow"
        >
          <Minus :size="14" aria-hidden="true" />
        </Button>
        <Button
          variant="ghost"
          size="icon"
          type="button"
          class="window-control"
          :aria-label="isMaximized ? '还原窗口' : '最大化'"
          :title="isMaximized ? '还原窗口' : '最大化'"
          @click="toggleMaximizeWindow"
        >
          <Copy v-if="isMaximized" :size="12" aria-hidden="true" />
          <Square v-else :size="12" aria-hidden="true" />
        </Button>
        <Button
          variant="ghost"
          size="icon"
          type="button"
          class="window-control close-control"
          aria-label="关闭"
          title="关闭"
          @click="closeWindow"
        >
          <X :size="14" aria-hidden="true" />
        </Button>
      </div>
    </header>

    <aside class="sidebar" :aria-hidden="!sidebarVisible">
      <div v-if="searchOpen" class="sidebar-search">
        <Search :size="16" aria-hidden="true" />
        <input
          ref="searchInput"
          v-model="searchQuery"
          type="search"
          aria-label="搜索会话"
          placeholder="搜索会话"
        />
        <button
          v-if="searchQuery"
          type="button"
          aria-label="清空搜索"
          title="清空搜索"
          @click="searchQuery = ''"
        >
          <X :size="14" />
        </button>
      </div>

      <nav class="primary-nav" aria-label="功能导航">
        <button
          v-for="mode in modes"
          :key="mode.id"
          class="primary-nav-item"
          :class="{ active: mode.id === activeModeId }"
          type="button"
          :disabled="!isModeAvailable(mode.id)"
          :aria-disabled="!isModeAvailable(mode.id)"
          :aria-current="mode.id === activeModeId ? 'page' : undefined"
          :title="isModeAvailable(mode.id) ? undefined : '该功能尚未开放'"
          @click="chooseMode(mode)"
        >
          <component :is="mode.icon" :size="19" aria-hidden="true" />
          <span>{{ mode.label }}</span>
          <span v-if="!isModeAvailable(mode.id)" class="nav-unavailable">未开放</span>
        </button>
      </nav>

      <section class="projects-panel" aria-label="项目会话">
        <div class="projects-heading">
          <span>项目</span>
          <button
            type="button"
            aria-label="新建会话"
            title="新建会话"
            @click="newSession"
          >
            <Plus :size="19" />
          </button>
        </div>

        <button
          class="project-folder"
          type="button"
          :aria-expanded="projectExpanded"
          @click="projectExpanded = !projectExpanded"
        >
          <FolderOpen :size="18" aria-hidden="true" />
          <span>SciBento 项目</span>
          <ChevronDown
            :size="15"
            class="folder-chevron"
            :class="{ expanded: projectExpanded }"
            aria-hidden="true"
          />
        </button>

        <div v-show="projectExpanded" class="project-sessions">
          <button
            v-for="session in filteredSessions"
            :key="session.id"
            class="project-session"
            :class="{
              active:
                session.id === activeSessionId &&
                activeModeId === session.modeId,
            }"
            type="button"
            @click="selectSession(session)"
          >
            <span class="session-indicator" :class="session.status" aria-hidden="true"></span>
            <span class="project-session-title">{{ session.title }}</span>
            <LoaderCircle
              v-if="session.status === 'running'"
              :size="14"
              class="spin"
              aria-label="运行中"
            />
          </button>
          <p v-if="!filteredSessions.length" class="search-empty">无匹配会话</p>
        </div>
      </section>

      <button class="settings-row" type="button" @click="settingsOpen = true">
        <Settings :size="19" aria-hidden="true" />
        <span>设置</span>
        <span
          class="runtime-indicator"
          :class="{ ready: runtimeReady, running: anySessionRunning }"
          :title="statusText"
          aria-hidden="true"
        ></span>
      </button>
    </aside>

    <main class="workspace-main">
      <header class="workspace-toolbar">
        <div class="toolbar-group">
          <button
            class="toolbar-button"
            type="button"
            aria-label="切换侧栏"
            title="切换侧栏"
            :aria-pressed="sidebarVisible"
            @click="sidebarVisible = !sidebarVisible"
          >
            <PanelLeft :size="21" />
          </button>
          <button
            class="toolbar-button"
            type="button"
            aria-label="上一个会话"
            title="上一个会话"
            :disabled="!canNavigateBack"
            @click="navigateSessions(1)"
          >
            <ChevronLeft :size="22" />
          </button>
          <button
            class="toolbar-button"
            type="button"
            aria-label="下一个会话"
            title="下一个会话"
            :disabled="!canNavigateForward"
            @click="navigateSessions(-1)"
          >
            <ChevronRight :size="22" />
          </button>
        </div>

        <div class="toolbar-group toolbar-right">
          <span class="toolbar-status" :title="statusText" aria-live="polite">
            <span class="toolbar-status-dot" :class="{ ready: runtimeReady, running }"></span>
            <span>{{ statusText }}</span>
          </span>
          <button
            class="toolbar-button"
            type="button"
            aria-label="运行详情"
            title="运行详情"
            @click="showSessionDetails"
          >
            <SquareTerminal :size="21" />
          </button>
          <button
            class="toolbar-button"
            :class="{ selected: inspectorVisible }"
            type="button"
            aria-label="切换检查器"
            title="切换检查器"
            :aria-expanded="inspectorVisible"
            @click="toggleInspector"
          >
            <PanelRight :size="21" />
          </button>
        </div>
      </header>

      <div class="canvas" :class="{ 'has-events': activeSession.events.length }">
        <CodexWorkspace
          v-show="activeModeId === 'codex'"
          ref="codexWorkspace"
          v-model:prompt="prompt"
          v-model:permission-mode="activePermissionMode"
          :project-path="selectedProjectPath"
          :events="activeSession.events"
          :running="running"
          :status-text="statusText"
          @update:project-path="handleCodexProjectChange"
          @new-session="newSession"
          @error="addEvent('error', $event)"
          @submit="runTurn"
        />
        <PaperWorkspace
          v-show="activeModeId === 'paper'"
          :permission-mode="codexPermissionMode"
        />
        <LatexWorkspace
          v-show="activeModeId === 'writing'"
          :permission-mode="codexPermissionMode"
        />
        <PresentationWorkspace
          v-show="activeModeId === 'slides'"
          :permission-mode="codexPermissionMode"
        />
        <template
          v-if="!['codex', 'paper', 'writing', 'slides'].includes(activeModeId)"
        >
        <svg
          class="halftone-art"
          :class="{ subtle: activeSession.events.length }"
          viewBox="0 0 900 460"
          aria-hidden="true"
        >
          <defs>
            <pattern id="scibento-dot-grid" width="10" height="10" patternUnits="userSpaceOnUse">
              <circle cx="5" cy="5" r="1.55" fill="#777777" />
            </pattern>
            <mask id="scibento-mark-mask">
              <rect width="900" height="460" fill="black" />
              <rect
                x="333"
                y="40"
                width="234"
                height="234"
                rx="56"
                fill="none"
                stroke="white"
                stroke-width="34"
              />
              <rect x="402" y="109" width="96" height="96" rx="22" fill="white" />
            </mask>
          </defs>
          <ellipse cx="450" cy="220" rx="360" ry="176" fill="url(#scibento-dot-grid)" opacity="0.13" />
          <rect
            x="60"
            y="15"
            width="780"
            height="420"
            fill="url(#scibento-dot-grid)"
            mask="url(#scibento-mark-mask)"
            opacity="0.64"
          />
        </svg>

        <section v-if="!activeSession.events.length" class="welcome-stage">
          <h1>{{ activeMode.question }}</h1>
        </section>

        <section v-else class="conversation-view" aria-label="任务运行记录">
          <header class="conversation-heading">
            <div>
              <span class="conversation-mode">
                <component :is="activeMode.icon" :size="15" aria-hidden="true" />
                {{ activeMode.label }}
              </span>
              <h1>{{ activeSession.title }}</h1>
            </div>
            <span v-if="activeSession.threadId" class="thread-chip" :title="activeSession.threadId">
              {{ shortId(activeSession.threadId) }}
            </span>
          </header>
          <div class="event-stream" aria-live="polite">
            <article
              v-for="event in activeSession.events"
              :key="event.id"
              class="event-row"
              :class="event.kind"
            >
              <time>{{ event.time }}</time>
              <span class="event-icon">
                <component :is="eventIcon(event.kind)" :size="15" aria-hidden="true" />
              </span>
              <p>{{ event.message }}</p>
            </article>
          </div>
        </section>

        <section class="composer-dock" aria-label="任务输入">
          <div class="prompt-stack">
            <div class="context-tray">
              <button class="context-chip" type="button" @click="showSessionDetails">
                <Monitor :size="18" aria-hidden="true" />
                <span>此计算机</span>
                <ChevronDown :size="15" aria-hidden="true" />
              </button>
              <button class="context-chip" type="button" @click="showSessionDetails">
                <FolderOpen :size="18" aria-hidden="true" />
                <span>选择项目</span>
                <ChevronDown :size="15" aria-hidden="true" />
              </button>
              <span v-if="running" class="tray-working">
                <LoaderCircle :size="14" class="spin" aria-hidden="true" />
                {{ statusText }}
              </span>
            </div>

            <div class="composer-box">
              <label class="sr-only" for="task-prompt">{{ activeMode.label }}任务输入</label>
              <textarea
                id="task-prompt"
                ref="promptElement"
                v-model="prompt"
                rows="1"
                :placeholder="activeMode.placeholder"
                :disabled="running"
                @focus="quickMenuOpen = false"
                @keydown.ctrl.enter.prevent="runTurn"
                @keydown.meta.enter.prevent="runTurn"
              ></textarea>

              <div class="composer-footer">
                <div class="composer-left">
                  <div class="quick-menu-wrap">
                    <button
                      class="composer-icon-button"
                      type="button"
                      aria-label="更多操作"
                      title="更多操作"
                      :aria-expanded="quickMenuOpen"
                      @click="quickMenuOpen = !quickMenuOpen"
                    >
                      <Plus :size="23" />
                    </button>
                    <div v-if="quickMenuOpen" class="quick-menu" role="menu">
                      <button type="button" role="menuitem" @click="newSession">
                        <Plus :size="16" aria-hidden="true" />
                        <span>新建会话</span>
                        <kbd>Ctrl N</kbd>
                      </button>
                      <button type="button" role="menuitem" @click="showSessionDetails">
                        <Monitor :size="16" aria-hidden="true" />
                        <span>运行环境</span>
                      </button>
                    </div>
                  </div>

                  <label class="mode-picker">
                    <component :is="activeMode.icon" :size="18" aria-hidden="true" />
                    <select
                      :value="activeModeId"
                      aria-label="任务类型"
                      @change="chooseModeById"
                    >
                      <option
                        v-for="mode in modes"
                        :key="mode.id"
                        :value="mode.id"
                        :disabled="!isModeAvailable(mode.id)"
                      >
                        {{ mode.label }}
                      </option>
                    </select>
                    <ChevronDown :size="15" aria-hidden="true" />
                  </label>
                </div>

                <div class="composer-right">
                  <span class="send-label">{{ running ? "正在生成…" : activeMode.action }}</span>
                  <button
                    class="send-button"
                    type="button"
                    :disabled="!canRun"
                    :aria-label="running ? '正在运行任务' : activeMode.action"
                    :title="running ? '正在运行任务' : activeMode.action"
                    @click="runTurn"
                  >
                    <LoaderCircle v-if="running" :size="21" class="spin" />
                    <ArrowUp v-else :size="22" aria-hidden="true" />
                  </button>
                </div>
              </div>
            </div>
          </div>
        </section>
        </template>
      </div>

      <aside v-if="inspectorVisible" class="inspector-drawer" aria-label="运行检查器">
        <header class="drawer-header">
          <div>
            <SquareTerminal :size="19" aria-hidden="true" />
            <strong>运行详情</strong>
          </div>
          <button
            type="button"
            aria-label="关闭检查器"
            title="关闭检查器"
            @click="inspectorVisible = false"
          >
            <X :size="19" />
          </button>
        </header>

        <div class="drawer-tabs" role="tablist" aria-label="检查器视图">
          <button
            type="button"
            role="tab"
            :aria-selected="inspectorTab === 'approval'"
            :class="{ active: inspectorTab === 'approval' }"
            @click="inspectorTab = 'approval'"
          >
            <ShieldCheck :size="15" aria-hidden="true" />
            审批
            <span v-if="pendingApprovalCount" class="tab-badge">{{ pendingApprovalCount }}</span>
          </button>
          <button
            type="button"
            role="tab"
            :aria-selected="inspectorTab === 'session'"
            :class="{ active: inspectorTab === 'session' }"
            @click="inspectorTab = 'session'"
          >
            <Info :size="15" aria-hidden="true" />
            会话
          </button>
        </div>

        <div v-if="inspectorTab === 'approval'" class="drawer-content">
          <div v-if="!approvals.length" class="drawer-empty">
            <ShieldCheck :size="26" aria-hidden="true" />
            <strong>暂无待确认请求</strong>
          </div>
          <article
            v-for="approval in approvals"
            :key="approval.requestId"
            class="approval-card"
          >
            <div class="approval-heading">
              <CircleAlert :size="17" aria-hidden="true" />
              <strong>人工确认</strong>
              <code>#{{ approval.requestId }}</code>
            </div>
            <p>{{ approval.humanSummary }}</p>
            <div class="approval-actions">
              <button
                type="button"
                :disabled="approval.busy"
                @click="decide(approval, false)"
              >
                <X :size="15" aria-hidden="true" />
                拒绝
              </button>
              <button
                type="button"
                class="approve"
                :disabled="approval.busy"
                @click="decide(approval, true)"
              >
                <Check :size="15" aria-hidden="true" />
                允许
              </button>
            </div>
          </article>
        </div>

        <div v-else class="drawer-content session-panel">
          <dl>
            <div>
              <dt>会话状态</dt>
              <dd>{{ sessionStatusLabel(activeSession.status) }}</dd>
            </div>
            <div>
              <dt>线程 ID</dt>
              <dd :title="activeSession.threadId ?? ''">{{ activeSession.threadId ?? "尚未创建" }}</dd>
            </div>
            <div>
              <dt>回合 ID</dt>
              <dd :title="activeSession.turnId ?? ''">{{ activeSession.turnId ?? "—" }}</dd>
            </div>
            <div>
              <dt>审批策略</dt>
              <dd>on-request</dd>
            </div>
            <div>
              <dt>沙箱模式</dt>
              <dd>workspace-write</dd>
            </div>
            <div>
              <dt>运行事件</dt>
              <dd>{{ activeSession.events.length }}</dd>
            </div>
          </dl>
          <div class="environment-strip">
            <Monitor :size="17" aria-hidden="true" />
            <div>
              <strong>隔离工作区</strong>
              <span>CODEX_HOME · AGENTS.md · artifacts/</span>
            </div>
          </div>
        </div>
      </aside>
    </main>
    <SettingsDialog :open="settingsOpen" @close="settingsOpen = false" />
  </div>
</template>

<style>
:root {
  color-scheme: dark;
  font-family: "Inter", "HarmonyOS Sans SC", sans-serif;
  color: #f1f1f1;
  background: #1e1e1e;
  font-synthesis: none;
  text-rendering: optimizeLegibility;
  -webkit-font-smoothing: antialiased;
  --bg: #1e1e1e;
  --app-sidebar: #1b1b1b;
  --surface: #2d2d2d;
  --surface-strong: #353535;
  --surface-hover: #3a3a3a;
  --app-border: #373737;
  --app-border-strong: #4a4a4a;
  --text: #f2f2f2;
  --text-muted: #b9b9b9;
  --text-subtle: #929292;
  --brand: #446be4;
  --brand-hover: #5b7ff0;
  --danger: #e57c70;
  --warning: #e1a85f;
  --success: #62c3aa;
  --focus: #8faaff;
}

* {
  box-sizing: border-box;
}

html,
body,
#app {
  width: 100%;
  height: 100%;
  margin: 0;
  overflow: hidden;
  background: var(--bg);
}

button,
textarea,
select,
input {
  font: inherit;
}

button {
  color: inherit;
}

button,
select,
input {
  -webkit-tap-highlight-color: transparent;
}

button:focus-visible,
select:focus-visible,
input:focus-visible,
textarea:focus-visible {
  outline: 2px solid var(--focus);
  outline-offset: 2px;
}

.sr-only {
  position: absolute;
  width: 1px;
  height: 1px;
  padding: 0;
  margin: -1px;
  overflow: hidden;
  clip: rect(0, 0, 0, 0);
  white-space: nowrap;
  border: 0;
}
</style>

<style scoped>
.app-shell {
  display: grid;
  grid-template-columns: 250px minmax(0, 1fr);
  grid-template-rows: 36px minmax(0, 1fr);
  width: 100%;
  height: 100vh;
  overflow: hidden;
  background: var(--bg);
}

.app-shell.sidebar-collapsed {
  grid-template-columns: 0 minmax(0, 1fr);
}

.window-topbar {
  z-index: 100;
  display: flex;
  grid-row: 1;
  grid-column: 1 / -1;
  align-items: center;
  min-width: 0;
  height: 36px;
  padding-left: 14px;
  border-bottom: 1px solid #292929;
  background: var(--app-sidebar);
  user-select: none;
}

.window-brand {
  display: flex;
  flex: none;
  align-items: center;
  min-width: 0;
  padding: 0 4px;
  pointer-events: none;
}

.window-wordmark {
  color: #f5f5f5;
  font-size: 14px;
  font-weight: 720;
  line-height: 1;
}

.topbar-icon-button {
  flex: none;
  width: 28px;
  height: 28px;
  margin-left: 7px;
  padding: 0;
  border: 0;
  border-radius: 6px;
  background: transparent;
  color: #8f8f8f;
  box-shadow: none;
}

.topbar-icon-button:hover {
  background: #2c2c2c;
  color: #ededed;
}

.window-drag-space {
  flex: 1;
  align-self: stretch;
  min-width: 24px;
}

.window-controls {
  display: flex;
  flex: none;
  align-self: stretch;
}

.window-control {
  width: 46px;
  height: 36px;
  padding: 0;
  border: 0;
  border-radius: 0;
  background: transparent;
  color: #a4a4a4;
  box-shadow: none;
  transform: none;
}

.window-control:hover {
  background: #2e2e2e;
  color: #f4f4f4;
}

.window-control:active {
  transform: none;
}

.window-control.close-control:hover {
  background: #c42b1c;
  color: #fff;
}

.window-control:focus-visible {
  outline-offset: -2px;
}

.sidebar {
  display: flex;
  grid-row: 2;
  grid-column: 1;
  flex-direction: column;
  min-width: 250px;
  min-height: 0;
  padding: 12px 16px;
  overflow: hidden;
  background: var(--app-sidebar);
  border-right: 1px solid var(--app-border);
}

.sidebar-collapsed .sidebar {
  visibility: hidden;
  pointer-events: none;
}

.toolbar-button,
.drawer-header button {
  display: grid;
  flex: none;
  place-items: center;
  border: 0;
  border-radius: 8px;
  background: transparent;
  color: #a4a4a4;
  cursor: pointer;
  transition:
    background-color 160ms ease,
    color 160ms ease;
}

.toolbar-button:hover:not(:disabled),
.drawer-header button:hover {
  background: #303030;
  color: #f1f1f1;
}

.sidebar-search {
  display: grid;
  grid-template-columns: 18px minmax(0, 1fr) 24px;
  align-items: center;
  gap: 7px;
  min-height: 40px;
  margin: 2px 4px 8px;
  padding: 0 8px 0 11px;
  border: 1px solid var(--app-border-strong);
  border-radius: 10px;
  background: #262626;
  color: var(--text-muted);
}

.sidebar-search input {
  min-width: 0;
  border: 0;
  outline: 0;
  background: transparent;
  color: var(--text);
  font-size: 14px;
}

.sidebar-search input::placeholder {
  color: #858585;
}

.sidebar-search button {
  display: grid;
  width: 24px;
  height: 24px;
  padding: 0;
  place-items: center;
  border: 0;
  border-radius: 6px;
  background: transparent;
  color: var(--text-subtle);
  cursor: pointer;
}

.primary-nav {
  display: grid;
  gap: 2px;
  margin-top: 4px;
}

.primary-nav-item {
  display: flex;
  align-items: center;
  gap: 14px;
  width: 100%;
  min-height: 41px;
  padding: 0 17px;
  border: 0;
  border-radius: 12px;
  background: transparent;
  color: #d0d0d0;
  cursor: pointer;
  font-size: 16px;
  font-weight: 450;
  text-align: left;
  transition:
    background-color 160ms ease,
    color 160ms ease;
}

.primary-nav-item svg {
  flex: none;
  color: #a7a7a7;
  transition: color 160ms ease;
}

.primary-nav-item:hover {
  background: #292929;
  color: #f1f1f1;
}

.primary-nav-item.active {
  background: #373737;
  color: #fff;
  font-weight: 560;
}

.primary-nav-item.active svg {
  color: #d8e2ff;
}

.primary-nav-item:disabled,
.primary-nav-item:disabled:hover {
  background: transparent;
  color: #666;
  cursor: not-allowed;
}

.primary-nav-item:disabled svg {
  color: #5c5c5c;
}

.nav-unavailable {
  margin-left: auto;
  color: #666;
  font-size: 11px;
  font-weight: 500;
  letter-spacing: 0;
}

.projects-panel {
  min-height: 0;
  margin-top: 14px;
  overflow: auto;
  border-top: 1px solid #303030;
  padding-top: 12px;
}

.projects-heading {
  display: flex;
  align-items: center;
  justify-content: space-between;
  min-height: 32px;
  padding: 0 12px 4px 16px;
  color: #b7b7b7;
  font-size: 15px;
  font-weight: 540;
}

.projects-heading button {
  display: grid;
  width: 34px;
  height: 34px;
  padding: 0;
  place-items: center;
  border: 0;
  border-radius: 8px;
  background: transparent;
  color: #b7b7b7;
  cursor: pointer;
}

.projects-heading button:hover:not(:disabled) {
  background: #2f2f2f;
  color: #fff;
}

.projects-heading button:disabled {
  cursor: not-allowed;
  opacity: 0.45;
}

.project-folder {
  display: grid;
  grid-template-columns: 22px minmax(0, 1fr) 16px;
  align-items: center;
  gap: 9px;
  width: 100%;
  min-height: 38px;
  padding: 0 13px 0 15px;
  border: 0;
  border-radius: 10px;
  background: transparent;
  color: #c9c9c9;
  cursor: pointer;
  font-size: 15px;
  text-align: left;
}

.project-folder:hover {
  background: #292929;
}

.folder-chevron {
  color: #888;
  transition: transform 160ms ease;
}

.folder-chevron.expanded {
  transform: rotate(180deg);
}

.project-sessions {
  display: grid;
  gap: 2px;
  padding: 2px 0 6px 28px;
}

.project-session {
  display: grid;
  grid-template-columns: 12px minmax(0, 1fr) 16px;
  align-items: center;
  gap: 9px;
  width: 100%;
  min-height: 38px;
  padding: 0 11px;
  border: 0;
  border-radius: 9px;
  background: transparent;
  color: #bcbcbc;
  cursor: pointer;
  font-size: 14px;
  text-align: left;
}

.project-session:hover:not(:disabled) {
  background: #292929;
  color: #f1f1f1;
}

.project-session.active {
  background: #2d2d2d;
  color: #fff;
}

.project-session:disabled:not(.active) {
  cursor: default;
  opacity: 0.55;
}

.session-indicator {
  width: 6px;
  height: 6px;
  border-radius: 50%;
  background: #777;
}

.session-indicator.running {
  background: var(--warning);
}

.session-indicator.completed {
  background: var(--success);
}

.session-indicator.error {
  background: var(--danger);
}

.project-session-title {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.search-empty {
  margin: 8px 10px;
  color: var(--text-subtle);
  font-size: 13px;
}

.settings-row {
  display: grid;
  grid-template-columns: 22px minmax(0, 1fr) 10px;
  align-items: center;
  gap: 10px;
  min-height: 40px;
  margin-top: auto;
  padding: 0 15px;
  border: 0;
  border-radius: 10px;
  background: transparent;
  color: #bdbdbd;
  cursor: pointer;
  font-size: 15px;
  text-align: left;
}

.settings-row:hover {
  background: #292929;
  color: #fff;
}

.runtime-indicator {
  width: 7px;
  height: 7px;
  border-radius: 50%;
  background: #707070;
}

.runtime-indicator.ready {
  background: var(--success);
}

.runtime-indicator.running {
  background: var(--warning);
}

.workspace-main {
  position: relative;
  display: grid;
  grid-row: 2;
  grid-column: 2;
  grid-template-rows: 64px minmax(0, 1fr);
  min-width: 0;
  min-height: 0;
  overflow: hidden;
  background: var(--bg);
}

.workspace-toolbar {
  position: relative;
  z-index: 12;
  display: flex;
  align-items: center;
  justify-content: space-between;
  min-width: 0;
  padding: 0 20px 0 16px;
  background: var(--bg);
}

.toolbar-group {
  display: flex;
  align-items: center;
  gap: 6px;
}

.toolbar-button {
  width: 40px;
  height: 40px;
}

.toolbar-button:disabled {
  cursor: default;
  opacity: 0.28;
}

.toolbar-button.selected {
  background: #303030;
  color: #dfe6ff;
}

.toolbar-right {
  min-width: 0;
}

.toolbar-status {
  display: inline-flex;
  align-items: center;
  gap: 8px;
  max-width: 230px;
  margin-right: 7px;
  overflow: hidden;
  color: #9e9e9e;
  font-size: 12px;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.toolbar-status-dot {
  flex: none;
  width: 7px;
  height: 7px;
  border-radius: 50%;
  background: #777;
}

.toolbar-status-dot.ready {
  background: var(--success);
}

.toolbar-status-dot.running {
  background: var(--warning);
}

.canvas {
  position: relative;
  display: grid;
  grid-template-rows: minmax(0, 1fr);
  min-width: 0;
  min-height: 0;
  overflow: hidden;
}

.halftone-art {
  position: absolute;
  z-index: 0;
  top: clamp(32px, 8vh, 96px);
  left: 50%;
  width: min(900px, 72vw);
  height: auto;
  pointer-events: none;
  transform: translateX(-50%);
  transition: opacity 220ms ease;
}

.halftone-art.subtle {
  opacity: 0.2;
}

.welcome-stage {
  position: relative;
  z-index: 1;
  display: flex;
  align-items: flex-end;
  justify-content: center;
  min-height: 0;
  padding: 0 32px clamp(230px, 31vh, 315px);
  text-align: center;
}

.welcome-stage h1 {
  max-width: 760px;
  margin: 0;
  color: #f4f4f4;
  font-size: clamp(32px, 3vw, 44px);
  font-weight: 650;
  line-height: 1.25;
  text-wrap: balance;
}

.conversation-view {
  position: relative;
  z-index: 1;
  display: grid;
  grid-template-rows: auto minmax(0, 1fr);
  min-width: 0;
  min-height: 0;
  padding: 18px 44px 218px;
}

.conversation-heading {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 18px;
  width: min(980px, 100%);
  margin: 0 auto 15px;
}

.conversation-mode {
  display: inline-flex;
  align-items: center;
  gap: 7px;
  margin-bottom: 5px;
  color: #aebbe8;
  font-size: 13px;
  font-weight: 560;
}

.conversation-heading h1 {
  margin: 0;
  color: var(--text);
  font-size: 24px;
  font-weight: 640;
  line-height: 1.3;
}

.thread-chip {
  flex: none;
  padding: 5px 8px;
  border: 1px solid var(--app-border);
  border-radius: 7px;
  background: #262626;
  color: #aaa;
  font-family: ui-monospace, "Cascadia Code", Consolas, monospace;
  font-size: 11px;
}

.event-stream {
  width: min(980px, 100%);
  min-height: 0;
  margin: 0 auto;
  overflow: auto;
  border-top: 1px solid var(--app-border);
}

.event-row {
  display: grid;
  grid-template-columns: 58px 28px minmax(0, 1fr);
  align-items: start;
  gap: 10px;
  padding: 13px 10px;
  border-bottom: 1px solid #303030;
  color: #d8d8d8;
  font-size: 15px;
  line-height: 1.55;
}

.event-row time {
  padding-top: 3px;
  color: #939393;
  font-family: ui-monospace, "Cascadia Code", Consolas, monospace;
  font-size: 12px;
}

.event-icon {
  display: grid;
  width: 25px;
  height: 25px;
  place-items: center;
  border-radius: 7px;
  background: #303030;
  color: #b8b8b8;
}

.event-row p {
  margin: 0;
  overflow-wrap: anywhere;
  user-select: text;
}

.event-row.user {
  border-left: 2px solid #6584ec;
  background: #23262f;
}

.event-row.user .event-icon {
  background: #303a5c;
  color: #b7c7ff;
}

.event-row.progress .event-icon {
  color: #b9c8ff;
}

.event-row.complete .event-icon {
  background: #243a34;
  color: #8fd8c2;
}

.event-row.error {
  color: #f0aaa3;
}

.event-row.error .event-icon {
  background: #402b2a;
  color: #ffb2aa;
}

.composer-dock {
  position: absolute;
  z-index: 8;
  right: 0;
  bottom: 30px;
  left: 0;
  padding: 0 28px;
  pointer-events: none;
}

.prompt-stack {
  width: min(800px, 100%);
  margin: 0 auto;
  pointer-events: auto;
}

.context-tray {
  position: relative;
  z-index: 0;
  display: flex;
  align-items: center;
  gap: 12px;
  width: calc(100% - 34px);
  min-height: 40px;
  margin: 0 auto -8px;
  padding: 0 20px 8px;
  border: 1px solid #3a3a3a;
  border-bottom: 0;
  border-radius: 18px 18px 0 0;
  background: #292929;
}

.context-chip {
  display: inline-flex;
  align-items: center;
  gap: 8px;
  min-height: 32px;
  padding: 0 10px;
  border: 0;
  border-radius: 9px;
  background: transparent;
  color: #d6d6d6;
  cursor: pointer;
  font-size: 14px;
  font-weight: 520;
  transition: background-color 150ms ease;
}

.context-chip svg:last-child {
  color: #9c9c9c;
}

.context-chip:hover {
  background: #353535;
}

.tray-working {
  display: inline-flex;
  align-items: center;
  gap: 7px;
  min-width: 0;
  margin-left: auto;
  overflow: hidden;
  color: #c3ccf3;
  font-size: 13px;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.composer-box {
  position: relative;
  z-index: 1;
  overflow: visible;
  border: 1px solid #444;
  border-radius: 24px;
  background: #323232;
  box-shadow: 0 14px 36px rgb(0 0 0 / 28%);
  transition:
    border-color 160ms ease,
    box-shadow 160ms ease;
}

.composer-box:focus-within {
  border-color: #596fc0;
  box-shadow:
    0 14px 36px rgb(0 0 0 / 28%),
    0 0 0 3px rgb(68 107 228 / 16%);
}

.composer-box textarea {
  display: block;
  width: 100%;
  min-height: 44px;
  max-height: 140px;
  resize: vertical;
  padding: 12px 22px 3px;
  border: 0;
  outline: 0;
  background: transparent;
  color: #f1f1f1;
  font-size: 16px;
  line-height: 1.55;
  user-select: text;
}

.composer-box textarea::placeholder {
  color: #989898;
}

.composer-box textarea:disabled {
  cursor: wait;
  opacity: 0.68;
}

.composer-footer {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 16px;
  padding: 2px 12px 7px 12px;
}

.composer-left,
.composer-right {
  display: flex;
  align-items: center;
  gap: 10px;
  min-width: 0;
}

.quick-menu-wrap {
  position: relative;
}

.composer-icon-button {
  display: grid;
  width: 36px;
  height: 36px;
  padding: 0;
  place-items: center;
  border: 0;
  border-radius: 50%;
  background: transparent;
  color: #ddd;
  cursor: pointer;
  transition:
    background-color 150ms ease,
    transform 100ms ease;
}

.composer-icon-button:hover {
  background: #414141;
}

.composer-icon-button:active {
  transform: scale(0.96);
}

.quick-menu {
  position: absolute;
  z-index: 30;
  bottom: calc(100% + 10px);
  left: 0;
  display: grid;
  gap: 3px;
  width: 220px;
  padding: 6px;
  border: 1px solid var(--app-border-strong);
  border-radius: 12px;
  background: #292929;
  box-shadow: 0 14px 34px rgb(0 0 0 / 36%);
}

.quick-menu button {
  display: grid;
  grid-template-columns: 20px minmax(0, 1fr) auto;
  align-items: center;
  gap: 9px;
  min-height: 38px;
  padding: 0 10px;
  border: 0;
  border-radius: 8px;
  background: transparent;
  color: #ddd;
  cursor: pointer;
  font-size: 14px;
  text-align: left;
}

.quick-menu button:hover {
  background: #3a3a3a;
  color: #fff;
}

.quick-menu kbd {
  color: #949494;
  font-family: ui-monospace, "Cascadia Code", Consolas, monospace;
  font-size: 11px;
}

.mode-picker {
  position: relative;
  display: inline-flex;
  align-items: center;
  gap: 8px;
  min-height: 36px;
  padding: 0 12px;
  border-radius: 12px;
  background: transparent;
  color: #d8d8d8;
  cursor: pointer;
  transition: background-color 150ms ease;
}

.mode-picker:hover {
  background: #414141;
}

.mode-picker svg {
  flex: none;
  pointer-events: none;
}

.mode-picker svg:last-child {
  color: #a4a4a4;
}

.mode-picker select {
  min-width: 82px;
  padding: 0 14px 0 0;
  border: 0;
  outline: 0;
  appearance: none;
  background: transparent;
  color: #d8d8d8;
  cursor: pointer;
  font-size: 15px;
}

.mode-picker select option {
  background: #292929;
  color: #f0f0f0;
}

.send-label {
  color: #a4a4a4;
  font-size: 14px;
  white-space: nowrap;
}

.send-button {
  display: grid;
  flex: none;
  width: 34px;
  height: 34px;
  padding: 0;
  place-items: center;
  border: 0;
  border-radius: 50%;
  background: var(--brand);
  color: #fff;
  cursor: pointer;
  transition:
    background-color 150ms ease,
    opacity 150ms ease,
    transform 100ms ease;
}

.send-button:hover:not(:disabled) {
  background: var(--brand-hover);
}

.send-button:active:not(:disabled) {
  transform: scale(0.95);
}

.send-button:disabled {
  cursor: not-allowed;
  opacity: 0.62;
}

.inspector-drawer {
  position: absolute;
  z-index: 20;
  top: 72px;
  right: 16px;
  bottom: 20px;
  display: grid;
  grid-template-rows: 52px auto minmax(0, 1fr);
  width: min(370px, calc(100% - 32px));
  overflow: hidden;
  border: 1px solid #444;
  border-radius: 16px;
  background: #272727;
  box-shadow: 0 22px 54px rgb(0 0 0 / 42%);
}

.drawer-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 0 14px 0 17px;
  border-bottom: 1px solid var(--app-border);
}

.drawer-header div {
  display: flex;
  align-items: center;
  gap: 9px;
}

.drawer-header strong {
  font-size: 15px;
  font-weight: 650;
}

.drawer-header button {
  width: 34px;
  height: 34px;
}

.drawer-tabs {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 4px;
  margin: 11px 12px 8px;
  padding: 4px;
  border-radius: 11px;
  background: #1f1f1f;
}

.drawer-tabs button {
  position: relative;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 7px;
  min-height: 36px;
  border: 0;
  border-radius: 8px;
  background: transparent;
  color: #aaa;
  cursor: pointer;
  font-size: 13px;
  font-weight: 560;
}

.drawer-tabs button.active {
  background: #383838;
  color: #fff;
}

.tab-badge {
  min-width: 19px;
  padding: 1px 5px;
  border-radius: 10px;
  background: #c85c4e;
  color: #fff;
  font-size: 11px;
  line-height: 1.35;
}

.drawer-content {
  min-height: 0;
  overflow: auto;
  padding: 8px 12px 16px;
}

.drawer-empty {
  display: flex;
  align-items: center;
  flex-direction: column;
  padding: 56px 20px;
  color: #888;
  text-align: center;
}

.drawer-empty svg {
  margin-bottom: 12px;
  color: #858585;
}

.drawer-empty strong {
  color: #bdbdbd;
  font-size: 14px;
  font-weight: 560;
}

.approval-card {
  margin-bottom: 11px;
  padding: 14px;
  border: 1px solid #61463f;
  border-left: 3px solid #d56b4f;
  border-radius: 11px;
  background: #302625;
}

.approval-heading {
  display: flex;
  align-items: center;
  gap: 7px;
  color: #f0ac8c;
}

.approval-heading strong {
  margin-right: auto;
  font-size: 13px;
}

.approval-heading code {
  padding: 2px 6px;
  border: 1px solid #66514a;
  border-radius: 5px;
  background: #3a2c29;
  color: #d6b8ad;
  font-family: ui-monospace, "Cascadia Code", Consolas, monospace;
  font-size: 10px;
}

.approval-card p {
  margin: 11px 0 13px;
  overflow-wrap: anywhere;
  color: #ede3df;
  font-size: 14px;
  line-height: 1.55;
  user-select: text;
}

.approval-actions {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 8px;
}

.approval-actions button {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 6px;
  min-height: 38px;
  border: 1px solid #5c514d;
  border-radius: 8px;
  background: #3a3533;
  color: #e6d6d0;
  cursor: pointer;
  font-size: 13px;
  font-weight: 600;
}

.approval-actions button:hover:not(:disabled) {
  background: #493e3b;
}

.approval-actions button.approve {
  border-color: #b95641;
  background: #b95641;
  color: #fff;
}

.approval-actions button.approve:hover:not(:disabled) {
  background: #c9644e;
}

.approval-actions button:disabled {
  cursor: wait;
  opacity: 0.55;
}

.session-panel dl {
  margin: 0;
  border-top: 1px solid var(--app-border);
}

.session-panel dl div {
  display: grid;
  grid-template-columns: 88px minmax(0, 1fr);
  gap: 10px;
  padding: 12px 4px;
  border-bottom: 1px solid var(--app-border);
  font-size: 13px;
}

.session-panel dt {
  color: #9c9c9c;
}

.session-panel dd {
  min-width: 0;
  margin: 0;
  overflow: hidden;
  color: #dedede;
  font-family: ui-monospace, "Cascadia Code", Consolas, monospace;
  font-size: 12px;
  text-overflow: ellipsis;
  white-space: nowrap;
  user-select: text;
}

.environment-strip {
  display: flex;
  align-items: center;
  gap: 10px;
  margin-top: 15px;
  padding: 12px;
  border: 1px solid #424c46;
  border-radius: 10px;
  background: #222b27;
  color: #8ccab7;
}

.environment-strip div {
  display: flex;
  flex-direction: column;
  min-width: 0;
}

.environment-strip strong {
  color: #cde2da;
  font-size: 13px;
  font-weight: 620;
}

.environment-strip span {
  margin-top: 2px;
  overflow: hidden;
  color: #8ea69d;
  font-size: 11px;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.spin {
  animation: spin 0.9s linear infinite;
}

@keyframes spin {
  to {
    transform: rotate(360deg);
  }
}

@media (max-width: 1100px) {
  .app-shell {
    grid-template-columns: 224px minmax(0, 1fr);
  }

  .sidebar {
    min-width: 224px;
  }

  .welcome-stage h1 {
    font-size: 32px;
  }

  .conversation-view {
    padding-right: 30px;
    padding-left: 30px;
  }
}

@media (max-width: 860px) {
  .app-shell {
    grid-template-columns: 0 minmax(0, 1fr);
  }

  .sidebar {
    visibility: hidden;
    pointer-events: none;
  }

  .toolbar-status {
    display: none;
  }

  .composer-dock {
    padding: 0 16px;
  }

  .send-label {
    display: none;
  }
}

@media (max-height: 720px) {
  .halftone-art {
    top: 22px;
    width: min(760px, 64vw);
  }

  .welcome-stage {
    padding-bottom: 224px;
  }

  .welcome-stage h1 {
    font-size: 30px;
  }

  .composer-dock {
    bottom: 24px;
  }

  .composer-box textarea {
    min-height: 48px;
    padding-top: 12px;
  }
}

@media (prefers-reduced-motion: reduce) {
  *,
  *::before,
  *::after {
    scroll-behavior: auto !important;
    animation-duration: 0.01ms !important;
    animation-iteration-count: 1 !important;
    transition-duration: 0.01ms !important;
  }
}
</style>
