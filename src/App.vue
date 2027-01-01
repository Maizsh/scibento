<script setup lang="ts">
import {
  papers,
  updatePaper,
  refreshPapers,
  destination,
  insertion,
  type Paper,
} from "./composables/useWriting";
import { vModal } from "@/composables/modal";
import {
  computed,
  defineAsyncComponent,
  nextTick,
  onMounted,
  onUnmounted,
  ref,
} from "vue";

import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import WindowTitleBar from "./layout/WindowTitleBar.vue";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { watch } from "vue";
import {
  approvalOwner,
  pageKey,
  isResolvingDocument,
  sessionForPage,
} from "./composables/agentPages";
import { useDocumentTabs } from "./composables/useDocumentTabs";
import { save, open as chooseFile } from "@tauri-apps/plugin-dialog";
import { chooseRoot, loadCatalog } from "./composables/useResearch";
import {
  actions,
  home,
  library,
  stored,
  type Tab,
} from "./composables/useWorkspaceTabs";
import {
  pendingEntry,
  norm,
  discover,
  directEntry,
  change,
  type WorkItem,
} from "./composables/useProjectWork";
import AppSidebar from "./layout/AppSidebar.vue";
import WorkspaceTabs from "./layout/WorkspaceTabs.vue";
import CommandPalette from "./layout/CommandPalette.vue";
import HomeWorkspace from "./features/home/HomeWorkspace.vue";
import ResourcePreview from "./features/library/ResourcePreview.vue";
import { Plus, Archive, Star, History, X, PenLine } from "lucide-vue-next";
import { tools, selectTool, type ToolPage, type AgentTool } from "./composables/agentTools";
import TurnComposer from "./features/codex/TurnComposer.vue";
import ArtifactCards from "./features/artifacts/ArtifactCards.vue";
import ArtifactDetail from "./features/artifacts/ArtifactDetail.vue";
import {
  history as outcomes,
  detail,
  selected,
  refreshHistory,
  type Version,
} from "./features/artifacts/history";
import ResourceLibrary from "./features/library/ResourceLibrary.vue";
import Organizer from "./features/library/Organizer.vue";
import ResourcePicker from "./features/library/ResourcePicker.vue";
import ProjectDialog from "./features/library/ProjectDialog.vue";
import {
  activeProjects,
  assets,
  canLaunch,
  connectResearch,
  draft,
  editProject,
  notice,
  report,
  type Asset,
} from "./composables/useResearch";
import CodexWorkspace from "./features/codex/CodexWorkspace.vue";
import SettingsDialog from "./components/SettingsDialog.vue";
import { initAppearance } from "./composables/useAppearance";
const PaperWorkspace = defineAsyncComponent(
  () => import("./features/paper-reader/PaperWorkspace.vue"),
);
const LatexWorkspace = defineAsyncComponent(
  () => import("./features/latex/LatexWorkspace.vue"),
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

function approvalText(summary: string) {
  const actions: Record<string, string> = {
    register_artifact: "登记科研成果并关联本轮文件",
    edit_resource: "修改项目中的原始文件",
    manage_resources: "合并或拆分程序资源",
    update_library: "更新项目资源库记录",
    get_project_context: "查看项目上下文",
    list_project_files: "列出项目文件",
    search_resources: "搜索项目资源",
    read_resource: "读取资源内容",
    inspect_artifact: "查看成果来源与文件",
    list_artifacts: "列出项目成果",
    get_history: "查看会话任务记录",
  };
  const name =
    /^本地科研工具请求确认 · Allow the scibento MCP server to run tool "([a-z_]+)"[?]$/.exec(
      summary,
    )?.[1];
  return name && Object.prototype.hasOwnProperty.call(actions, name)
    ? "允许 Agent " + actions[name] + "？"
    : summary;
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

import { newPermissions } from "./features/codex/permissions";
import type {
  ApprovalItem,
  Activity,
  ActivityGroup,
} from "./features/codex/permissions";
type CodexPermissionMode =
  | "default"
  | "read-only"
  | "workspace"
  | "danger-full-access";

type EventKind =
  | "user"
  | "assistant"
  | "progress"
  | "system"
  | "complete"
  | "error";

interface LogEntry {
  activity?: ActivityGroup;
  run?: string;
  id: number;
  kind: EventKind;
  message: string;
  time: string;
}

interface SessionItem {
  page: Tab;
  reuse?: string;
  revise?: boolean;
  project: string;
  localPath: string;
  isolated: boolean;
  program?: string;
  references: Asset[];
  id: string;
  modeId: string;
  favorite?: boolean;
  archived?: boolean;
  title: string;
  threadId: string | null;
  turnId: string | null;
  status: "idle" | "running" | "completed" | "interrupted" | "error";
  streamEventId: number | null;
  events: LogEntry[];
}

const desktopRuntime = "__TAURI_INTERNALS__" in window;
const codexWorkspace = ref<InstanceType<typeof CodexWorkspace> | null>(null);

const tabBar = ref<InstanceType<typeof WorkspaceTabs>>();
const libraryView = ref<InstanceType<typeof ResourceLibrary> | null>(null);
const scope = ref("");
const sidebarState = stored<Record<string, boolean>>("agent.open", {});
const lastChat = stored<Record<string, string>>("agent.last", {});
const historyOpen = ref(false);
const NativeCli = defineAsyncComponent(() => import("./features/codex/NativeCli.vue"));
const cliPages = ref(new Map<string, ToolPage>());
const cliKey = computed(() => pageKey(current.value));
const toolPage = computed(() => cliPages.value.get(cliKey.value));
const activeTool = computed(() => toolPage.value?.active ?? "agent");
const cliOpen = computed(() => activeTool.value !== "agent");
function switchTool(tool: AgentTool) {
  historyOpen.value = false;
  selectTool(cliPages.value, cliKey.value, tool);
  if (tool === "agent") nextTick(() => editor.value?.focus());
}
function toolRunning(tool: AgentTool) {
  return tool === "agent"
    ? pageBusy.value
    : toolPage.value?.terminals.some((item) => item.provider === tool && item.running);
}
const panel = computed({
  get: () => !!sidebarState.value[pageKey(current.value)],
  set: (open: boolean) => {
    sidebarState.value[pageKey(current.value)] = open;
    if (!open) historyOpen.value = false;
  },
});
const picking = ref(false);
const organizing = ref<{ scope: string; initial?: string }>();

const statusText = ref(desktopRuntime ? "桥接待命" : "桌面核心");
const approvals = ref<ApprovalItem[]>([]);
const editor = ref<InstanceType<typeof TurnComposer>>();
const pending = computed(() =>
  approvals.value.filter((a) =>
    a.sessionId
      ? a.sessionId === activeSessionId.value
      : a.pageKey === pageKey(current.value),
  ),
);
const pickingOffset = ref<number>();
function mention(offset: number) {
  pickingOffset.value = offset;
  picking.value = true;
}
function removeMention(id: string) {
  const s = activeSession.value;
  s.references = s.references.filter((a) => a.id !== id);
}
function showApproval() {
  const first = approvals.value[0];
  const target = first
    ? sessions.value.find((s) => s.id === first.sessionId)
    : sessions.value.find((s) => s.status === "running");
  if (target) selectSession(target);
  else {
    const source = tabs.value.find(
      (t) => pageKey(t) === approvals.value[0]?.pageKey,
    );
    if (source) go(source);
    panel.value = true;
    historyOpen.value = false;
  }
  nextTick(() => codexWorkspace.value?.reveal());
}
const settingsOpen = ref(false);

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

const sessions = ref<SessionItem[]>([createSession(home)]);
const activeSessionId = ref(sessions.value[0].id);
const unlisteners: UnlistenFn[] = [];

const activeSession = computed(
  () =>
    sessions.value.find((session) => session.id === activeSessionId.value) ??
    sessions.value[0],
);
// Elevated access belongs to this session only and is never restored on launch.
const permissions = ref<Record<string, ReturnType<typeof newPermissions>>>({});
const access = computed(() => {
  const id = activeSession.value.id;
  permissions.value[id] ??= newPermissions();
  return permissions.value[id];
});
const operations = ref<Record<string, { id: string; stopping: boolean }>>({});
async function stopTurn() {
  const session = activeSession.value;
  const op = operations.value[session.id];
  if (!op || op.stopping) return;
  op.stopping = true;
  try {
    await invoke("stop_agent_turn", { operationId: op.id });
  } catch (e) {
    if (operations.value[session.id] === op) {
      op.stopping = false;
      report(e);
    }
  }
}
const running = computed(() => activeSession.value.status === "running");
const pendingApprovalCount = computed(() => approvals.value.length);
function createSession(page: Tab, project = page.project || ""): SessionItem {
  const id = "session-" + crypto.randomUUID();
  return {
    id,
    modeId: page.kind,
    page: { ...page },
    program: page.program,
    project,
    localPath: "",
    isolated: false,
    references: [],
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

function sessionStatusLabel(status: SessionItem["status"]): string {
  const labels: Record<SessionItem["status"], string> = {
    idle: "待命",
    running: "运行中",
    interrupted: "已停止",
    completed: "已完成",
    error: "未完成",
  };
  return labels[status];
}

function appendEvent(session: SessionItem, kind: EventKind, message: string) {
  session.events.push({
    id: nextEventId++,
    kind,
    message,
    time: timeLabel(),
  });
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

function finishAssistantStream(session: SessionItem, messages: string[]) {
  session.streamEventId = null;
  const lastUser = session.events.map((e) => e.kind).lastIndexOf("user");
  const replies = session.events
    .slice(lastUser + 1)
    .filter((e) => e.kind === "assistant");
  if (!replies.length)
    for (const msg of messages) appendEvent(session, "assistant", msg);
  else if (messages.length === replies.length)
    messages.forEach((msg, i) => (replies[i].message = msg));
}

function sessionForThread(threadId?: string | null): SessionItem | null {
  if (!threadId) {
    return null;
  }
  const existing = sessions.value.find(
    (session) => session.threadId === threadId,
  );
  if (existing) {
    return existing;
  }
  return null;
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
  return null;
}

async function registerEvents(): Promise<void> {
  if (!desktopRuntime) {
    return;
  }

  unlisteners.push(
    await listen<Activity & { workspace_id: string; thread_id: string }>(
      "turn:activity",
      ({ payload: a }) => {
        const session = eventSession(a.workspace_id, a.thread_id);
        if (!session || session.status !== "running") return;
        let entry = session.events.find(
          (e) => e.activity && !e.activity.finished,
        );
        if (!entry) {
          appendEvent(session, "progress", "");
          entry = session.events[session.events.length - 1];
          entry.activity = { started: Date.now(), items: [] };
        }
        const items = entry.activity!.items;
        const previous = [...items]
          .reverse()
          .find(
            (x) =>
              x.kind === a.kind && x.id === a.id && x.status === "inProgress",
          );
        if (previous)
          Object.assign(previous, a, { title: a.title || previous.title });
        else items.push(a);
      },
    ),
    await listen<ProgressPayload>("turn:progress", (event) => {
      const step = event.payload.step_text;
      const target = eventSession(
        event.payload.workspace_id,
        event.payload.thread_id,
      );
      if (!target) {
        return;
      }
      if (!step.startsWith("Codex · ")) appendEvent(target, "progress", step);
      if (step === "Codex · agentMessage") target.streamEventId = null;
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
      const target = eventSession(
        event.payload.workspace_id,
        event.payload.thread_id,
      );
      const approval: ApprovalItem = {
        requestId: event.payload.request_id,
        humanSummary: approvalText(event.payload.human_summary),
        busy: false,
        sessionId: target?.id,
        pageKey: pageKey(
          approvalOwner(event.payload.workspace_id, tabs.value) ??
            current.value,
        ),

        threadId: event.payload.thread_id,
      };
      approvals.value = [
        approval,
        ...approvals.value.filter(
          (item) => item.requestId !== approval.requestId,
        ),
      ];

      if (target?.id === activeSessionId.value) {
        statusText.value = "等待审批";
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
      showApproval();
    }),
  );
}

const sidebarVisible = stored("sidebar", true),
  left = stored("left", 222),
  right = stored("right", 380);
const menu = ref(false),
  palette = ref(false),
  focus = ref(false);
const {
  tabs,
  current,
  go,
  recent,
  past,
  future,
  travel,
  close,
  others,
  pin,
  move,
  docTabs,
  dirty,
  paperView,
  latexView,
  activeModeId,
  activeFile,
  documentRef,
  openExisting,
  openDocument,
  openManuscript,
  openAsset,
  canCloseWindow,
} = useDocumentTabs(scope);
watch(() => tabs.value.map(pageKey), (keys) => {
  for (const key of cliPages.value.keys()) {
    if (!keys.includes(key) && key !== cliKey.value) cliPages.value.delete(key);
  }
});


const prompts = ref<Record<string, string>>({});
const prompt = computed({
  get: () => prompts.value[activeSessionId.value] || "",
  set: (s: string) => (prompts.value[activeSessionId.value] = s),
});
const pageBusy = computed(() =>
  sessions.value.some(
    (s) => pageKey(s.page) === pageKey(current.value) && s.status === "running",
  ),
);
const pageApprovals = computed(
  () =>
    approvals.value.filter((a) =>
      a.sessionId
        ? sessions.value.some(
            (s) =>
              s.id === a.sessionId &&
              pageKey(s.page) === pageKey(current.value),
          )
        : a.pageKey === pageKey(current.value),
    ).length,
);
const sessionSearch = ref(""),
  archive = ref(false);
const filteredSessions = computed(() =>
  sessions.value
    .filter(
      (s) =>
        pageKey(s.page) === pageKey(current.value) &&
        !!s.archived === archive.value &&
        s.title.toLowerCase().includes(sessionSearch.value.toLowerCase()),
    )
    .sort((a, b) => Number(!!b.favorite) - Number(!!a.favorite)),
);
const renaming = ref(""),
  nameDraft = ref("");
function rename(s: SessionItem) {
  if (renaming.value === s.id && nameDraft.value.trim()) {
    s.title = nameDraft.value.trim();
    saveSession(s);
  }
  renaming.value = "";
}
function resize(e: PointerEvent, end = false) {
  const width = end ? right : left,
    initial = width.value;
  function drag(ev: PointerEvent) {
    width.value = Math.max(
      end ? 320 : 200,
      Math.min(
        end ? 680 : 360,
        initial + (ev.clientX - e.clientX) * (end ? -1 : 1),
      ),
    );
  }
  window.addEventListener("pointermove", drag);
  window.addEventListener(
    "pointerup",
    () => window.removeEventListener("pointermove", drag),
    { once: true },
  );
}
function focusActiveComposer() {
  switchTool("agent");
}
function activate(s: SessionItem) {
  activeSessionId.value = s.id;
  scope.value = s.project;
  lastChat.value[pageKey(s.page)] = s.id;
  statusText.value = sessionStatusLabel(s.status);
  sessionSearch.value = "";
  archive.value = false;
  historyOpen.value = false;
  renaming.value = "";
  pickingOffset.value = undefined;
}
function selectSession(s: SessionItem) {
  const key = pageKey(s.page);
  if (s.page.kind === "slides") return report("旧演示会话已归档");
  if (pageKey(current.value) !== key) {
    const existing = tabs.value.find((t) => pageKey(t) === key);
    const collision = tabs.value.some((t) => t.id === s.page.id);
    go(
      existing ?? {
        ...s.page,
        id: collision ? crypto.randomUUID() : s.page.id,
      },
    );
  }
  activate(s);
  panel.value = true;
  focusActiveComposer();
}
function switchScope(id: string) {
  if (scope.value === id || current.value.project) return;
  const old = activeSession.value;
  if (
    !old.events.length &&
    !old.threadId &&
    !old.reuse &&
    !pending.value.length
  ) {
    old.project = id;
    scope.value = id;
    permissions.value[old.id] = newPermissions();
    return;
  }
  newSession(false, id);
}
function newSession(
  expand = true,
  project = current.value.project || scope.value,
) {
  const s = createSession(current.value, project);
  sessions.value.unshift(s);
  activate(s);
  if (expand) {
    panel.value = true;
    focusActiveComposer();
  }
}
function startWritingPrompt(task: string) {
  const selected = latexView.value?.selectionText()?.trim();
  const context = selected ? "\n\n" + selected : "";
  prompt.value = [prompt.value, task + context].filter(Boolean).join("\n");
  focusActiveComposer();
}
function askReader(text: string) {
  prompt.value = [prompt.value, text].filter(Boolean).join("\n");
  historyOpen.value = false;
  panel.value = true;
  focusActiveComposer();
}
function togglePanel() {
  if (!panel.value && pageApprovals.value && !pending.value.length) {
    const owner = sessions.value.find(
      (s) =>
        pageKey(s.page) === pageKey(current.value) &&
        approvals.value.some((a) => a.sessionId === s.id),
    );
    if (owner) return selectSession(owner);
  }
  panel.value = !panel.value;
  if (panel.value && (!cliOpen.value || pageApprovals.value)) focusActiveComposer();
}
function bindPage(t: Tab) {
  const k = pageKey(t);
  const s = sessionForPage(sessions.value, k, lastChat.value[k]);
  if (s) activate(s);
  else newSession(false, t.project || "");
}
// A component can finish opening a document after its tab has gone into the background.
function resolveDocument(t: Tab) {
  const provisional = sessions.value.find((s) =>
    isResolvingDocument(s.page, t),
  );
  if (!provisional) return;
  const old = pageKey(provisional.page),
    key = pageKey(t);
  const known = sessions.value.some((s) => pageKey(s.page) === key);
  const pending = sessions.value.filter((s) => pageKey(s.page) === old);
  for (const s of pending) {
    if (
      known &&
      !s.events.length &&
      !prompts.value[s.id] &&
      !s.references.length &&
      !s.reuse &&
      !s.favorite &&
      s.title === "新会话"
    ) {
      sessions.value = sessions.value.filter((x) => x !== s);
      continue;
    }
    s.page = { ...t };
    if (s.events.length) saveSession(s);
    if (lastChat.value[old] === s.id) lastChat.value[key] = s.id;
  }
  if (sidebarState.value[old] !== undefined)
    sidebarState.value[key] = sidebarState.value[old];
  delete sidebarState.value[old];
  delete lastChat.value[old];
}
watch(
  () => tabs.value.map((t) => t.external),
  () => {
    for (const t of tabs.value) if (t.external) resolveDocument(t);
  },
  { flush: "sync" },
);
watch(
  () => pageKey(current.value),
  () => {
    resolveDocument(current.value);
    bindPage(current.value);
  },
  { flush: "sync" },
);
function showLibrary(id = "", overview = false) {
  go(
    library(
      overview ? "概览" : id ? "资源" : "资源库",
      id,
      activeProjects.value.find((p) => p.id === id)?.name,
    ),
  );
}
function savedProject(id: string) {
  // An archived project should no longer be selectable through a stale tab.
  if (!id) {
    const archived = (t: Tab) =>
      t.kind === "library" &&
      !!t.project &&
      !activeProjects.value.some((p) => p.id === t.project);
    showLibrary();
    for (const t of tabs.value.filter(archived)) {
      t.pinned = false;
      void close(t);
    }
    recent.value = recent.value.filter((t) => !archived(t));
    return;
  }
  showLibrary(id, true);
}
function resume(t: Tab) {
  const existing = tabs.value.find(
    (other) =>
      other.kind === t.kind && other.external && other.external === t.external,
  );
  if (existing) {
    go(existing);
    return;
  }
  if (t.kind === "codex") {
    if (t.external) showChat(t.external);
    else panel.value = true;
  } else go(t);
}
watch(
  () => current.value.id,
  () => {
    const t = current.value;
    focus.value = false;
    menu.value = false;

    detail.value = t.kind === "artifact" ? t.external || "" : "";
  },
  { flush: "sync" },
);
watch(detail, (id) => {
  const v = selected(id);
  if (v)
    go({
      kind: "artifact",
      id: "version/" + id,
      external: id,
      title: v.title + " v" + v.version,
      project: v.project,
    });
  else if (!id && activeModeId.value === "artifact") {
    if (past.value.length) travel();
    else go(home);
  }
});
function openPath(path: string) {
  const a = assets.value.find((a) => a.path === path);
  if (a) return openAsset(a);
  const title = path.split(/[/\\]/).pop() || path;
  if (/\.pdf$/i.test(path)) openDocument("paper", title, path);
  else if (/\.tex$/i.test(path)) openDocument("writing", title, path);
  else if (/\.pptx?$/i.test(path)) report("请用系统应用打开演示文稿");
  else void importPath(path);
}
async function importPath(source: string) {
  try {
    await invoke("import_resource", { source, project: scope.value });
    await loadCatalog(true);
    showLibrary(scope.value);
    report("已导入资源副本");
  } catch (e) {
    report(e);
  }
}
async function action(a: string) {
  menu.value = false;
  if (a === "设置") {
    settingsOpen.value = true;
    return;
  }
  if (a === "搜索") {
    palette.value = true;
    return;
  }
  if (a === "审批") {
    showApproval();
    return;
  }
  switch (actions.indexOf(a)) {
    case 0:
      return newSession();
    case 1:
      return editProject();
    case 4:
      return createPaper();
    case 5:
      browsing.value = true;
      return;
    case 7:
      editProject(undefined, false);
      return chooseRoot();
  }
  try {
    const path = await chooseFile({
      multiple: false,
      filters:
        a === actions[2]
          ? [{ name: "PDF", extensions: ["pdf"] }]
          : a === actions[6]
            ? [{ name: "科研文档", extensions: ["pdf", "tex"] }]
            : undefined,
    });
    if (path) {
      if (a === actions[3]) await importPath(path);
      else openPath(path);
    }
  } catch (e) {
    report(e);
  }
}
function handleWindowKeydown(e: KeyboardEvent) {
  if (
    e.isComposing ||
    e.defaultPrevented ||
    document.querySelector("dialog[open]")
  )
    return;
  const k = e.key.toLowerCase();
  if (organizing.value) {
    if (k === "escape") organizing.value = undefined;
    return;
  }
  if (k === "escape") {
    if (palette.value) palette.value = false;
    else if (historyOpen.value) historyOpen.value = false;
    else if (tabBar.value?.dismiss() || libraryView.value?.dismiss()) return;
    else if (draft.value) draft.value = null;
    else if (menu.value) menu.value = false;
    else if (picking.value) picking.value = false;
    else if (settingsOpen.value) settingsOpen.value = false;
    else if (focus.value) focus.value = false;
    else if (panel.value) panel.value = false;
    else if (activeModeId.value === "artifact") detail.value = "";
    return;
  }
  if (settingsOpen.value || picking.value || draft.value || palette.value)
    return;
  if (!e.metaKey && !e.ctrlKey) {
    if (
      k === " " &&
      activeModeId.value === "library" &&
      !(e.target as HTMLElement)?.closest("input,textarea,[contenteditable]")
    ) {
      e.preventDefault();
      libraryView.value?.preview();
    }
    return;
  }
  if (/^[1-9]$/.test(k)) {
    const t = tabs.value[Number(k) - 1];
    if (t) go(t);
  } else if (k === "k" || k === "t") palette.value = true;
  else if (k === "b") {
    focus.value = false;
    sidebarVisible.value = !sidebarVisible.value;
  } else if (k === "n") {
    focus.value = false;
    createPaper();
  } else if (k === "w") void close(current.value);
  else if (k === "o") void action(actions[6]);
  else if (k === ",") settingsOpen.value = true;
  else if (k === "a" && e.shiftKey) togglePanel();
  else if (k === "f" && e.shiftKey) {
    if (activeModeId.value === "paper" || activeModeId.value === "writing") {
      panel.value = false;
      focus.value = !focus.value;
    } else palette.value = true;
  } else if (k === "[" || k === "]") travel(k === "[");
  else return;
  e.preventDefault();
}
function externalPdf(e: Event) {
  const value = (e as CustomEvent).detail;
  openPath(typeof value === "string" ? value : value.path);
}
function dropped(e: DragEvent) {
  const ids = e.dataTransfer?.getData("sci-assets")?.split(",") || [];
  if (!ids.length) return;
  const list = assets.value.filter((a) => ids.includes(a.id));
  appendReferences(list);
}
function appendReferences(list: Asset[]) {
  attachMany([
    ...new Map(
      [...activeSession.value.references, ...list].map((a) => [a.id, a]),
    ).values(),
  ]);
}
onMounted(() => {
  initAppearance();
  if (desktopRuntime) {
    void refreshHistory();
    void invoke<SessionItem[]>("chat_history")
      .then((saved) => {
        for (const session of saved) {
          if (sessions.value.some((s) => s.id === session.id)) continue;
          session.page ??= session.project
            ? library(
                "概览",
                session.project,
                activeProjects.value.find((p) => p.id === session.project)
                  ?.name,
              )
            : home;
          session.threadId = null;
          for (const e of session.events)
            nextEventId = Math.max(nextEventId, e.id + 1);
          if (session.status === "running")
            session.events.push({
              kind: "system",
              time: timeLabel(),
              id: nextEventId++,
              message: "上次运行已中断，请检查任务记录。",
            });
          session.streamEventId = null;
          for (const e of session.events)
            if (e.activity && !e.activity.finished)
              e.activity.finished = Date.now();
          if (session.status === "running") session.status = "error";

          sessions.value.push(session);
        }
        const placeholder = activeSession.value;
        const key = pageKey(current.value);
        const restored = sessionForPage(
          sessions.value.filter((s) => s.events.length > 0),
          key,
          lastChat.value[key],
        );
        if (
          restored &&
          placeholder.project === (current.value.project || "") &&
          !placeholder.events.length &&
          !prompt.value &&
          !placeholder.references.length &&
          !placeholder.reuse &&
          !placeholder.program
        ) {
          sessions.value = sessions.value.filter((s) => s !== placeholder);
          activate(restored);
        }
      })
      .catch(report);
  }
  if (desktopRuntime)
    void connectResearch()
      .then((stop) => unlisteners.push(stop))
      .catch(report);
  window.addEventListener("keydown", handleWindowKeydown);
  if (desktopRuntime)
    void getCurrentWindow()
      .onCloseRequested(async (event) => {
        if (!(await canCloseWindow())) event.preventDefault();
      })
      .then((stop) => unlisteners.push(stop))
      .catch(report);
  window.addEventListener("paper:open-path", externalPdf);
  if (desktopRuntime)
    void listen("menu:open_pdf", () => action(actions[2])).then((f) =>
      unlisteners.push(f),
    );
  if (desktopRuntime)
    void registerEvents().catch((error: unknown) => {
      addEvent("error", errorMessage(error));
    });
});

onUnmounted(() => {
  window.removeEventListener("keydown", handleWindowKeydown);
  window.removeEventListener("paper:open-path", externalPdf);

  for (const unlisten of unlisteners) {
    unlisten();
  }
});
const currentProject = computed(() =>
  activeProjects.value.find((p) => p.id === activeSession.value.project),
);
const workspaceContext = computed(() => {
  if (activeModeId.value === "library") return libraryView.value?.item;
  if (activeModeId.value === "paper")
    return (
      activeFile.value ||
      assets.value.find(
        (a) =>
          a.origin === "paper" && a.external === paperView.value?.paper?.id,
      )
    );
  if (activeModeId.value === "writing" && !latexView.value?.homeVisible) {
    const v = latexView.value;
    const path = (v?.project?.rootPath + "/" + v?.activeFilePath)
      .split("\\")
      .join("/");
    return (
      assets.value.find((a) => a.path.split("\\").join("/") === path) ??
      assets.value.find(
        (a) => a.origin === "latex" && a.external === v?.project?.id,
      )
    );
  }
  return activeFile.value;
});
const currentProgram = computed(() =>
  assets.value.find((a) => a.id === activeSession.value.program),
);
const paperDraft = ref<{
  name: string;
  template: string;
  root: string;
  id: string;
  error: string;
}>();
const creatingPaper = ref(false);
function createPaper() {
  const project = activeProjects.value.find(
    (p) => p.id === current.value.project,
  );
  paperDraft.value = {
    name: "",
    template: "zh_article",
    root: project?.root || "",
    id: project?.id || "",
    error: "",
  };
}
async function choosePaperLocation() {
  try {
    const path = await chooseFile({ directory: true, multiple: false });
    if (path && paperDraft.value) {
      paperDraft.value.root = path;
      paperDraft.value.id =
        activeProjects.value.find(
          (p) =>
            norm(path) === norm(p.root) ||
            norm(path).startsWith(norm(p.root) + "/"),
        )?.id || "";
    }
  } catch (e) {
    report(e);
  }
}
async function savePaper() {
  const draft = paperDraft.value;
  if (!draft || creatingPaper.value) return;
  creatingPaper.value = true;
  try {
    const summary = await invoke<{
      id: string;
      name: string;
      rootPath: string;
    }>("create_latex_project", {
      name: draft.name,
      template: draft.template,
      parentPath: draft.root || null,
    });
    paperDraft.value = undefined;
    go({
      kind: "writing",
      project: draft.id,
      title: summary.name,
      path: summary.rootPath + "/main.tex",
      external: summary.id,
      id: crypto.randomUUID(),
    });
    await Promise.all([refreshPapers(), loadCatalog(true)]);
  } catch (e) {
    draft.error = errorMessage(e);
  } finally {
    creatingPaper.value = false;
  }
}
const browsing = ref(false);
const reader = computed(() =>
  ["writing", "paper"].includes(activeModeId.value),
);
const hideRail = computed(
  () => reader.value || focus.value || !sidebarVisible.value,
);
function renamePaper(p: Paper, name: string) {
  updatePaper(p.path, { name });
  for (const t of tabs.value)
    if (
      t.kind === "writing" &&
      ((p.external && p.external === t.external) ||
        norm(t.path || "") === norm(p.path))
    )
      t.title = t.alias = name;
}
async function relocatePaper(p: Paper) {
  if (!p.external) return;
  const main = await chooseFile({
    multiple: false,
    filters: [{ name: "LaTeX", extensions: ["tex"] }],
  });
  if (!main) return;
  try {
    for (const t of tabs.value.filter(
      (t) => t.kind === "writing" && t.external === p.external,
    )) {
      await close(t);
      if (tabs.value.some((x) => x.id === t.id))
        return report("请先关闭原论文标签");
    }
    const next = await invoke<{ rootPath: string; mainFile: string }>(
      "relocate_paper",
      { projectId: p.external, main },
    );
    const path = next.rootPath + "/" + next.mainFile;
    updatePaper(path, {
      name: p.title,
      star: p.star,
      chapter: p.chapter,
      last: Date.now(),
    });
    await Promise.all([discover(), refreshPapers()]);
    const rebound = papers.value.find(
      (x) => x.external === p.external && x.available,
    );
    if (rebound) await enterPaper(rebound);
  } catch (e) {
    report(errorMessage(e));
  }
}
async function enterPaper(p: Paper) {
  if (!p.available) {
    if (p.external && p.relocatable) await relocatePaper(p);
    else report("找不到主文件：" + p.path);
    return;
  }
  const asset = destination.value;
  const id = await openManuscript(p, undefined, p.title);
  if (id) {
    updatePaper(p.path, { last: Date.now() });
    destination.value = undefined;
    if (asset) insertion.value = { id, asset };
    if (!p.external) void refreshPapers();
  }
}
async function exportPaper(p: Paper) {
  try {
    const dest = await save({
      defaultPath: p.title.replace(/[\\/:*?"<>|]/g, "-") + ".texproj.zip",
      filters: [{ name: "LaTeX 工程", extensions: ["zip"] }],
    });
    if (!dest) return;
    const id =
      p.external ||
      (
        await invoke<{ id: string }>("open_manuscript", {
          root: p.root,
          entry: norm(p.path).slice(norm(p.root).length + 1),
        })
      ).id;
    await invoke("export_latex_project", {
      projectId: id,
      destinationPath: dest,
    });
    report("已导出论文工程");
  } catch (e) {
    report(e);
  }
}
async function browsePaper(kind: "tex" | "folder" | "zip") {
  try {
    const path = await chooseFile({
      directory: kind === "folder",
      multiple: false,
      filters:
        kind === "folder"
          ? undefined
          : [{ name: kind === "tex" ? "LaTeX" : "ZIP", extensions: [kind] }],
    });
    if (!path) return;
    browsing.value = false;
    if (kind === "tex") {
      await discover();
      openPath(path);
      return;
    }
    const r = await invoke<{ id: string }>(
      kind === "folder" ? "open_latex_folder" : "import_latex_project",
      kind === "folder" ? { path } : { sourcePath: path, name: null },
    );
    await refreshPapers();
    const p = papers.value.find((p) => p.external === r.id);
    if (p) await enterPaper(p);
    else report("未找到论文入口");
    void loadCatalog(true);
  } catch (e) {
    report(e);
  }
}
watch(
  () => [
    current.value.id,
    latexView.value?.project?.id,
    latexView.value?.activeFilePath,
  ],
  () => {
    const p = latexView.value?.project;
    if (
      p &&
      current.value.kind === "writing" &&
      latexView.value?.activeFilePath
    )
      updatePaper(p.rootPath + "/" + p.mainFile, {
        last: Date.now(),
        chapter: latexView.value.activeFilePath,
      });
  },
);
watch(
  () => current.value.kind,
  (kind) => {
    if (kind === "writing") void refreshPapers();
  },
);
function openWork(w: WorkItem) {
  change(w, { last: Date.now() });
  if (w.paper) void openManuscript(w.paper, undefined, w.name);
  else if (w.asset?.origin === "bundle") startProgram(w.asset, w.project);
  else if (w.asset) openAsset({ ...w.asset, projects: [w.project] });
}
function startProgram(a: Asset, explicitProject?: string) {
  const owner = activeProjects.value.find(
    (p) =>
      a.projects.includes(p.id) &&
      (a.path === p.root ||
        a.path.startsWith(p.root + "/") ||
        a.path.startsWith(p.root + "\\")) &&
      (explicitProject
        ? p.id === explicitProject
        : !current.value.project || current.value.project === p.id),
  );
  if (!owner) return report("请选择程序所属项目");
  go({
    kind: "file",
    id: "program/" + owner.id + "/" + a.id,
    asset: a.id,
    path: a.path,
    title: a.name,
    project: owner.id,
    program: a.path === owner.root ? undefined : a.id,
  });
  if (explicitProject) return;
  if (activeSession.value.events.length || prompt.value) newSession(false);
  attach(a);
  panel.value = true;
  focusActiveComposer();
}
function attachMany(list: Asset[]) {
  picking.value = false;
  if (running.value) return report("请等待当前任务完成");
  if (list.length > 12) return report("每次最多引用 12 个资源");
  const old = activeSession.value.references;
  let text = prompt.value;
  for (const item of old)
    if (!list.some((x) => x.id === item.id))
      text = text.replace("@" + item.name, "");
  const added = list.filter((a) => !old.some((x) => x.id === a.id));
  if (added.length) {
    const at = pickingOffset.value ?? text.length;
    const prefix = text.slice(0, at);
    text =
      prefix +
      (prefix && !/\s$/.test(prefix) ? " " : "") +
      added.map((a) => "@" + a.name).join(" ") +
      " " +
      text.slice(at);
  }
  pickingOffset.value = undefined;
  prompt.value = text;
  activeSession.value.references = list;
  if (activeModeId.value === "home" && !panel.value) return;
  historyOpen.value = false;
  panel.value = true;
  focusActiveComposer();
}
function attach(a: Asset) {
  const list = activeSession.value.references;
  attachMany(list.some((r) => r.id === a.id) ? list : [...list, a]);
}
async function attachCurrent() {
  const a = workspaceContext.value;
  if (!a) return;
  if (
    activeModeId.value === "writing" &&
    latexView.value?.activeFilePath &&
    !(await latexView.value.saveCurrent())
  )
    return;
  if (activeModeId.value === "paper" && paperView.value?.selection) {
    const selection = paperView.value.selection;
    prompt.value += "第 " + selection.page + " 页：“" + selection.text + "” ";
  }
  attach(a);
}
function nativeAssistantMessages(outcome: TurnOutcome): string[] {
  const completed = outcome.completed as {
    turn?: { items?: unknown };
    items?: unknown;
  } | null;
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

function showChat(id: string) {
  const s = sessions.value.find((x) => x.id === id);
  if (!s) return report("未找到原会话，仍可在详情中查看任务记录");
  selectSession(s);
}
function useVersion(v: Version, edit = false) {
  pickingOffset.value = undefined;
  if (activeProjects.value.every((p) => p.id !== v.project) && v.project)
    return report("请先恢复已归档项目");
  const text = prompt.value;
  const mentions = activeSession.value.references;

  if (
    activeSession.value.project !== v.project ||
    (!activeSession.value.isolated && !!activeSession.value.events.length) ||
    activeSession.value.localPath ||
    running.value
  ) {
    const changedPage =
      current.value.project && current.value.project !== v.project;
    if (changedPage) showLibrary(v.project, true);
    newSession(true, v.project);
    activeSession.value.localPath = "";
    if (!changedPage) {
      prompt.value = text;
      activeSession.value.references = [...mentions];
    }
  }
  const s = activeSession.value;
  s.isolated = true;
  s.program = undefined;
  s.reuse = v.id;
  s.revise = edit;
  picking.value = false;
  if (edit && !prompt.value) prompt.value = "请基于当前成果生成新版本，";
  panel.value = true;
  focusActiveComposer();
}
function confirmMaterials(summary: string) {
  const sessionId = activeSessionId.value;
  panel.value = true;
  return new Promise<boolean>((resolve) => {
    approvals.value.unshift({
      requestId: crypto.randomUUID(),
      humanSummary: summary,
      busy: false,
      sessionId,
      local: resolve,
    });
    nextTick(() => codexWorkspace.value?.reveal());
  });
}
function saveSession(s: SessionItem) {
  void invoke("chat_history", {
    save: { ...s, references: [], reuse: undefined, revise: false },
  }).catch(report);
}

async function runTurn() {
  const session = activeSession.value;
  const rawPrompt = prompt.value;
  const displayText = rawPrompt.trim();
  const writing = latexView.value;
  const paper = writing?.project;
  const readerDoc = paperView.value?.paper;
  if (current.value.kind === "paper" && !readerDoc)
    return report("正在载入文献，请稍后发送");
  if (current.value.kind === "writing" && !paper)
    return report("请等待论文载入后再发送");
  const projectPath =
    paper || session.project || session.isolated
      ? null
      : session.localPath || null;
  if (paper && writing && !(await writing.saveCurrent())) return;
  if (!displayText || session.status === "running") {
    return;
  }

  if (/^\/整理(?:\s|$)/.test(displayText)) {
    organizing.value = {
      scope: session.project || scope.value,
      initial: displayText.slice(3).trim(),
    };
    prompt.value = "";
    return;
  }
  const refs = [...session.references];
  const outside = refs.filter((a) => !a.projects.includes(session.project));
  if (pending.value.length) return;
  const reused = session.reuse ? selected(session.reuse) : undefined;
  if (session.reuse && !reused) return report("引用的成果已不可用");
  const material = [
    ...(readerDoc && !session.threadId
      ? ["文献正文 · " + readerDoc.title]
      : []),
    ...outside.map((a) => a.path),
    ...(reused
      ? [
          reused.title +
            " v" +
            reused.version +
            " · " +
            reused.files.length +
            " 个文件",
        ]
      : []),
  ];
  const approval = access.value.approval;
  if (
    approval !== "never" &&
    material.length &&
    !(await confirmMaterials(
      "向当前会话和模型提供以下材料？\n" + material.join("\n"),
    ))
  )
    return;
  if (
    session !== activeSession.value ||
    running.value ||
    rawPrompt !== prompt.value ||
    approval !== access.value.approval ||
    refs.length !== session.references.length ||
    refs.some((a) => !session.references.includes(a)) ||
    reused?.id !== session.reuse
  )
    return;
  const operationId = crypto.randomUUID();
  operations.value[session.id] = { id: operationId, stopping: false };

  const resources = {
    operationId,
    paperId: paper?.id,
    readerId: readerDoc?.id,
    approvalPolicy: approval,
    reuse: session.reuse,
    revise: session.revise,
    project: session.project,
    isolated: !session.project || session.isolated,
    program: session.program,
    page: {
      page: paper
        ? "论文 " + paper.mainFile + " / " + writing?.activeFilePath
        : current.value.view || activeModeId.value,
      asset: workspaceContext.value?.id,
      version: detail.value || undefined,
    },
    assets: refs.map((a) => a.id),
    approved: outside.map((a) => a.id),
  };
  session.references = [];

  session.status = "running";
  session.streamEventId = null;
  if (session.title === "新会话") {
    session.title =
      displayText.length > 22 ? `${displayText.slice(0, 22)}…` : displayText;
  }
  if (activeSessionId.value === session.id) {
    lastChat.value[pageKey(session.page)] = session.id;
    statusText.value = "正在连接 Agent…";
  }
  appendEvent(
    session,
    "user",
    [
      ...(reused ? ["@" + reused.title + " v" + reused.version] : []),

      rawPrompt,
    ].join("\n"),
  );
  saveSession(session);
  prompt.value = "";

  try {
    let outcome: TurnOutcome;
    try {
      outcome = await invoke<TurnOutcome>("run_agent_turn", {
        ...resources,
        request: {
          threadId: session.threadId,
          workspaceId: session.id,
          projectPath,
          prompt: rawPrompt,
          permissionMode: "default",
        },
      });
    } catch (error) {
      if (!session.threadId || errorCode(error) !== "thread_not_found") {
        throw error;
      }
      if (operations.value[session.id]?.stopping) {
        session.status = "interrupted";
        appendEvent(session, "system", "任务已停止");
        if (session.id === activeSessionId.value) statusText.value = "已停止";
        return;
      }
      // A runtime config change restarts the isolated sidecar, so continue in a fresh thread.
      session.threadId = null;
      outcome = await invoke<TurnOutcome>("run_agent_turn", {
        ...resources,
        request: {
          threadId: null,
          workspaceId: session.id,
          projectPath,
          prompt: rawPrompt,
          permissionMode: "default",
        },
      });
    }
    const info = outcome.completed as {
      paperReview?: { files: unknown[] };
      researchRun?: string;
      researchWarning?: string;
      artifactCount?: number;
    };
    const stopped = outcome.status === "interrupted";
    if (paper)
      window.dispatchEvent(
        new CustomEvent("paper:review", { detail: paper.id }),
      );
    const summary = readerDoc
      ? stopped
        ? "已停止"
        : outcome.status === "completed"
          ? "问答结束"
          : "问答未完成"
      : paper
        ? stopped
          ? "已停止，未应用副本修改"
          : outcome.status !== "completed"
            ? "任务未完成，原稿未变"
            : info.paperReview
              ? "待审阅 · " +
                info.paperReview.files.length +
                " 个文件，原稿未变"
              : "对话结束"
        : stopped
          ? "任务已停止，已执行的更改会保留"
          : info.researchWarning
            ? "成果保存失败"
            : outcome.status !== "completed"
              ? "本轮状态 · " + outcome.status
              : info.artifactCount == null
                ? "对话结束"
                : info.artifactCount
                  ? "已保存 " + info.artifactCount + " 项科研成果"
                  : "对话结束 · 未检测到新增或修改的成果";
    session.threadId = (outcome.completed as { threadReset?: boolean })
      ?.threadReset
      ? null
      : outcome.threadId;
    session.turnId = outcome.turnId || null;
    session.status = stopped
      ? "interrupted"
      : outcome.status === "completed"
        ? "completed"
        : "error";
    if (activeSessionId.value === session.id) {
      statusText.value = summary;
    }
    finishAssistantStream(session, nativeAssistantMessages(outcome));
    appendEvent(
      session,
      stopped
        ? "system"
        : outcome.status === "completed"
          ? "complete"
          : "error",
      summary,
    );
    session.events[session.events.length - 1].run = info.researchRun;
    if (info.researchWarning)
      appendEvent(session, "error", "保存成果失败：" + info.researchWarning);
    session.reuse = undefined;
    session.revise = false;
  } catch (error) {
    session.references = refs;
    prompts.value[session.id] = rawPrompt;
    session.status = "error";
    session.streamEventId = null;
    if (activeSessionId.value === session.id) {
      statusText.value = "任务未启动";
    }
    appendEvent(session, "error", errorMessage(error));
  } finally {
    delete operations.value[session.id];
    for (const e of session.events)
      if (e.activity && !e.activity.finished) {
        e.activity.finished = Date.now();
        for (const step of e.activity.items)
          if (step.status === "inProgress") step.status = "interrupted";
      }
    approvals.value = approvals.value.filter((a) => a.sessionId !== session.id);

    saveSession(session);
    void refreshHistory();
    if (session.project) void loadCatalog();
    if (activeSessionId.value === session.id && panel.value) {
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
    if (!approval.local)
      await invoke("respond_approval", {
        requestId: approval.requestId,
        approved,
      });
    approvals.value = approvals.value.filter(
      (item) => item.requestId !== approval.requestId,
    );
    if (approval.local) {
      approval.local(approved);
      return;
    }
    const target = sessions.value.find(
      (session) => session.id === approval.sessionId,
    );
    if (target?.id === activeSessionId.value) {
      statusText.value =
        target.status === "running" ? "继续执行任务" : "审批已提交";
    }
    if (target)
      appendEvent(
        target,
        "system",
        (approved ? "已允许 · " : "已拒绝 · ") +
          approval.humanSummary.replace(/^允许 Agent (.+)？$/, "$1"),
      );
  } catch (error) {
    approval.busy = false;
    const target = sessions.value.find(
      (session) => session.id === approval.sessionId,
    );
    if (target) appendEvent(target, "error", errorMessage(error));
    else report(error);
  }
}
</script>
<template>
  <div
    class="desk"
    @click="menu = false"
    :style="{
      '--rail': hideRail ? '0px' : left + 'px',
      '--agent': right + 'px',
    }"
  >
    <WindowTitleBar
      v-model:palette="palette"
      :show-search="focus"
      :title="reader ? current.title : ''"
    />
    <AppSidebar
      v-show="!hideRail"
      :current="current"
      @go="go"
      @paper="enterPaper"
      @settings="settingsOpen = true"
    />
    <main class="desk-main">
      <div v-if="!hideRail" class="resize" @pointerdown.prevent="resize" />
      <WorkspaceTabs
        ref="tabBar"
        :current="current"
        :tabs="tabs"
        :dirty="dirty"
        :back="!!past.length"
        :forward="!!future.length"
        :panel="panel"
        :pending="pageApprovals"
        :busy="pageBusy"
        @travel="travel"
        @toggle="sidebarVisible = !sidebarVisible"
        @home="go(home)"
        @browse="palette = true"
        @more="latexView?.toggleTools()"
        @history="latexView?.showHistory()"
        @search="palette = true"
        @go="go"
        @move="move"
        @close="close"
        @others="others"
        @pin="pin"
        @panel="togglePanel"
      />
      <div class="desk-body">
        <div class="desk-stage">
          <HomeWorkspace
            v-if="activeModeId === 'home'"
            @open="enterPaper"
            @create="createPaper"
            @browse="browsing = true"
            @export="exportPaper"
            @rename="renamePaper"
          />
          <KeepAlive :max="8"
            ><ResourceLibrary
              @work="openWork"
              @create-paper="createPaper"
              @details="panel = false"
              v-if="activeModeId === 'library'"
              ref="libraryView"
              :key="current.id + '/' + current.view"
              :scope="current.project || ''"
              :page="current.view || ''"
              :panel="panel"
              @open="openAsset"
              @program="startProgram"
              @attach="attach"
              @many="appendReferences"
              @project="savedProject"
              @organize="organizing = { scope: current.project || '' }"
              @navigate="go(library($event, current.project, current.title))"
          /></KeepAlive>
          <component
            v-for="t in docTabs"
            :key="t.id"
            :is="t.kind === 'paper' ? PaperWorkspace : LatexWorkspace"
            @settings="settingsOpen = true"
            @attach="attach"
            @open-asset="openAsset"
            @create="createPaper"
            @browse="browsing = true"
            :ref="(d) => documentRef(t, d)"
            v-show="t.id === current.id"
            :active="
              t.id === current.id &&
              !settingsOpen &&
              !palette &&
              !picking &&
              !draft
            "
            v-bind="
              t.kind === 'writing'
                ? { documentPending: !!(t.path || t.external) }
                : {}
            "
            :compact="t.id === current.id && (panel || focus)"
            :permission-mode="codexPermissionMode"
            @entry="
              (file: string) => {
                const root = latexView?.project?.rootPath;
                if (root)
                  void openManuscript({
                    ...directEntry(root + '/' + file, t.project || ''),
                    root,
                  });
              }
            "
            @ask="askReader"
            @open-path="openPath"
            @open-existing="openExisting(t, $event)"
            @project-list="go(home)"
          />
          <div v-if="activeModeId === 'file'" class="file-page">
            <template v-if="activeFile"
              ><h2>{{ activeFile.name }}</h2>
              <button @click="attach(activeFile)">交给 Agent</button
              ><button
                @click="
                  invoke('open_resource', {
                    id: activeFile.id,
                    editor:
                      activeFile.origin !== 'bundle' &&
                      !canLaunch(activeFile.path),
                    folder: false,
                  }).catch(report)
                "
              >
                {{
                  activeFile.origin === "bundle"
                    ? "打开目录"
                    : canLaunch(activeFile.path)
                      ? "系统应用打开"
                      : "VS Code"
                }}</button
              ><ResourcePreview
                v-if="activeFile.origin !== 'bundle'"
                :asset="activeFile"
                detail
            /></template>
            <p v-else>资源暂不可用，请检查原始路径。</p>
          </div>
          <template v-if="activeModeId === 'artifact'"
            ><ArtifactDetail @use="useVersion" @chat="showChat" />
            <p v-if="!selected(detail)">正在检查成果版本与来源…</p></template
          >
        </div>
        <section
          class="agent-area side"
          v-show="panel"
          aria-label="当前页面 Agent"
          @dragover.prevent
          @drop.prevent="dropped"
        >
          <div class="resize" @pointerdown.prevent="resize($event, true)" />
          <div v-if="desktopRuntime" class="agent-heading agent-tools" role="group" aria-label="切换助手">
            <button
              v-for="(name, tool) in tools"
              :key="tool"
              :aria-pressed="activeTool === tool"
              :title="toolRunning(tool) ? name + ' · 运行中' : name"
              @click="switchTool(tool)"
            >
              {{ name }}
              <i v-if="toolRunning(tool)" role="img" aria-label="运行中" />
            </button>
          </div>
          <div class="agent-heading">
            <template v-if="cliOpen">
              <button v-if="pageApprovals" @click="showApproval">待审批</button>
              <div id="native-cli-toolbar" />
            </template>
            <template v-else>
              <span :title="current.title">{{
                historyOpen ? "会话历史" : activeSession.title
              }}</span>
              <button title="新会话" @click="newSession()"><Plus /></button>
              <button
                title="会话历史"
                :aria-expanded="historyOpen"
                @click="historyOpen = !historyOpen"
              >
                <History />
              </button>
            </template>
            <button title="关闭侧栏" @click="panel = false"><X /></button>
          </div>
          <template v-for="[key, page] in cliPages" :key="key">
            <NativeCli
              v-for="terminal in page.terminals"
              :key="terminal.provider"
              v-show="key === cliKey && activeTool === terminal.provider"
              :visible="panel && key === cliKey && activeTool === terminal.provider"
              :provider="terminal.provider"
              :root="key === cliKey && activeModeId === 'writing' ? latexView?.project?.rootPath : undefined"
              :blocked="activeModeId === 'writing' && !!(latexView?.dirty || latexView?.saving)"
              @running="terminal.running = $event"
            />
          </template>
          <aside v-if="historyOpen && !cliOpen" class="session-list">
            <p v-if="!filteredSessions.length">暂无匹配会话</p>
            <input v-model="sessionSearch" placeholder="搜索会话" />
            <button @click="archive = !archive">
              {{ archive ? "返回会话" : "查看已归档" }}
            </button>
            <div
              v-for="s in filteredSessions"
              :key="s.id"
              class="session-line"
              :class="{ chosen: s.id === activeSessionId }"
            >
              <input
                v-if="renaming === s.id"
                v-model="nameDraft"
                @keydown.enter="rename(s)"
                @blur="rename(s)"
                @keydown.esc="renaming = ''"
              />
              <template v-else
                ><button :title="s.title" @click="selectSession(s)">
                  <span
                    >{{ approvals.some((a) => a.sessionId === s.id) ? "● " : ""
                    }}{{ s.title }}</span
                  >
                </button>
                <button
                  title="重命名"
                  @click="
                    renaming = s.id;
                    nameDraft = s.title;
                  "
                >
                  <PenLine />
                </button>
                <button
                  :title="s.favorite ? '取消收藏会话' : '收藏会话'"
                  @click="
                    s.favorite = !s.favorite;
                    saveSession(s);
                  "
                >
                  <Star :fill="s.favorite ? 'currentColor' : 'none'" />
                </button>
                <button
                  :title="archive ? '恢复' : '归档'"
                  :disabled="
                    s.status === 'running' ||
                    approvals.some((a) => a.sessionId === s.id)
                  "
                  @click="
                    s.archived = !s.archived;
                    saveSession(s);
                    if (s.archived && s.id === activeSessionId) newSession();
                  "
                >
                  <Archive /></button
              ></template>
            </div>
          </aside>

          <CodexWorkspace
            v-show="!historyOpen && !cliOpen"
            class="docked"
            :key="activeSessionId"
            ref="codexWorkspace"
            :approvals="pending"
            @decide="decide"
            :events="activeSession.events"
            :running="running"
            :status-text="statusText"
          >
            <template v-if="activeModeId === 'paper'" #starters>
              <div class="writing-starters">
                <button
                  v-for="task in [
                    '总结全文，标明页码',
                    '研究方法与创新点',
                    '实验设计与局限',
                  ]"
                  :key="task"
                  @click="askReader(task)"
                >
                  {{ task }}
                </button>
              </div>
            </template>
            <template v-else-if="activeModeId === 'writing'" #starters>
              <div class="writing-starters">
                <button
                  v-for="task in [
                    '润色这一段，保留原意',
                    '检查数据与正文是否一致',
                    '推荐可以引用的文献',
                  ]"
                  :key="task"
                  @click="startWritingPrompt(task)"
                >
                  {{ task }}
                </button>
              </div>
            </template>
            <template #results="{ run }">
              <ArtifactCards
                :items="outcomes.versions.filter((v) => v.run === run)"
              />
            </template>
            <TurnComposer
              :key="activeSessionId"
              :paper="latexView?.project?.name || paperView?.paper?.title"
              :locked="!!current.project"
              :session="activeSessionId"
              v-model:prompt="prompt"
              v-model:approval="access.approval"
              :scope="scope"
              :directory="
                currentProgram?.path ||
                currentProject?.root ||
                activeSession.localPath
              "
              :references="activeSession.references"
              :running="running"
              :stopping="operations[activeSession.id]?.stopping"
              @mention="mention"
              @scope="switchScope"
              @stop="stopTurn"
              @remove="removeMention"
              @preview="openAsset"
              ref="editor"
              @submit="runTurn"
            >
              <div v-if="activeSession.reuse" class="context-line">
                <button
                  :disabled="running"
                  @click="activeSession.reuse = undefined"
                >
                  {{ activeSession.revise ? "修改" : "引用" }} ·
                  {{ selected(activeSession.reuse)?.title }} v{{
                    selected(activeSession.reuse)?.version
                  }}
                  ×
                </button>
              </div>
            </TurnComposer>
          </CodexWorkspace>
        </section>
      </div>
    </main>
    <button
      v-if="pendingApprovalCount && !pageApprovals"
      class="approval-float"
      @click="showApproval"
    >
      待审批 {{ pendingApprovalCount }}
    </button>
    <dialog
      v-if="browsing"
      v-modal
      class="choose-entry"
      @cancel="browsing = false"
    >
      <h2>打开论文</h2>
      <button @click="browsePaper('tex')">选择 .tex 文件</button
      ><button @click="browsePaper('folder')">打开工程文件夹</button
      ><button @click="browsePaper('zip')">导入 ZIP 工程</button
      ><button @click="browsing = false">取消</button>
    </dialog>
    <dialog
      v-if="destination"
      v-modal
      class="choose-entry"
      @cancel="destination = undefined"
    >
      <h2>插入论文</h2>
      <button
        v-for="p in papers.filter((p) => p.available)"
        :key="p.path"
        :title="p.path"
        @click="enterPaper(p)"
      >
        {{ p.title }}
      </button>
      <button
        v-if="!papers.length"
        @click="
          destination = undefined;
          createPaper();
        "
      >
        新建论文</button
      ><button @click="destination = undefined">取消</button>
    </dialog>
    <CommandPalette
      @paper="enterPaper"
      @work="openWork"
      v-if="palette"
      :sessions="sessions"
      :recent="recent"
      @close="palette = false"
      @action="action"
      @go="resume"
      @attach="attach"
      @open="openAsset"
      @chat="showChat"
      @use="useVersion(selected($event)!)"
    />
    <dialog
      v-if="pendingEntry"
      v-modal
      class="choose-entry"
      @cancel="pendingEntry = undefined"
    >
      <h2>选择论文主文件</h2>
      <button
        v-for="p in pendingEntry.papers"
        :key="p.path"
        @click="openManuscript(p, pendingEntry.path)"
      >
        {{ p.title }} · {{ p.path.split(/[\\/]/).pop() }}
      </button>
      <button
        @click="
          openManuscript(directEntry(pendingEntry.path, pendingEntry.project))
        "
      >
        将所选文件作为独立主文件
      </button>
      <button @click="pendingEntry = undefined">取消</button>
    </dialog>
    <dialog
      v-if="paperDraft"
      v-modal
      class="choose-entry"
      @cancel="paperDraft = undefined"
    >
      <form @submit.prevent="savePaper">
        <h2>新建论文</h2>
        <input
          v-model.trim="paperDraft.name"
          placeholder="论文名称"
          aria-label="论文名称"
          required
          autofocus
        />
        <div class="paper-templates" role="group" aria-label="模板">
          <button
            v-for="t in [
              ['zh_article', '中文期刊'],
              ['en_article', '英文期刊'],
              ['thesis', '学位论文'],
            ] as const"
            :key="t[0]"
            type="button"
            :aria-pressed="t[0] === paperDraft.template"
            @click="paperDraft.template = t[0]"
          >
            <i :class="t[0]"></i>{{ t[1] }}
          </button>
        </div>
        <button type="button" @click="choosePaperLocation">
          {{ paperDraft.root || "保存位置 · 应用论文库" }}
        </button>
        <p v-if="paperDraft.error">{{ paperDraft.error }}</p>
        <button type="submit" :disabled="creatingPaper">创建</button
        ><button type="button" @click="paperDraft = undefined">取消</button>
      </form>
    </dialog>
    <ProjectDialog @saved="savedProject" />
    <Organizer
      v-if="organizing"
      v-bind="organizing"
      @close="organizing = undefined"
    />
    <ResourcePicker
      v-if="picking"
      @use="useVersion"
      :project="scope"
      :selected="activeSession.references"
      :current="workspaceContext"
      @current="
        picking = false;
        attachCurrent();
      "
      @close="
        picking = false;
        pickingOffset = undefined;
      "
      @add="attachMany"
    />
    <button
      v-if="notice"
      class="research-notice"
      role="alert"
      @click="notice = ''"
    >
      {{ notice }}
    </button>
    <SettingsDialog :open="settingsOpen" @close="settingsOpen = false" />
  </div>
</template>

<style>
.writing-starters {
  display: grid;
  gap: 8px;
  pointer-events: auto;
}
.writing-starters button {
  color: var(--text);
  background: var(--surface);
  padding: 9px 13px;
  border: 1px solid var(--app-border);
  border-radius: 10px;
  cursor: pointer;
}
.writing-starters button:hover {
  color: var(--focus);
}
.paper-templates {
  display: flex;
  gap: 8px;
}
.choose-entry .paper-templates button {
  text-align: center;
  border: 1px solid var(--app-border);
  font-size: 13px;
}
.choose-entry .paper-templates button[aria-pressed="true"] {
  border-color: var(--focus);
  background: var(--tint);
  color: var(--focus);
}
.paper-templates i {
  display: block;
  width: 42px;
  height: 54px;
  background: white;
  margin: 2px auto 10px;
  padding: 7px;
  box-shadow: 0 1px 4px #0003;
}
.paper-templates i::before,
.paper-templates i::after {
  content: "";
  display: block;
  margin: 0 auto 5px;
  width: 72%;
  height: 3px;
  background: #485650;
}
.paper-templates i::after {
  width: 100%;
  height: 28px;
  background: repeating-linear-gradient(#b7bfbb 0 1px, transparent 1px 4px);
}
.paper-templates .en_article::after {
  mask: linear-gradient(to right, black 46%, transparent 46% 54%, black 54%);
}
.paper-templates .thesis::before {
  margin-top: 9px;
}
.paper-templates .thesis::after {
  width: 55%;
  height: 6px;
  margin-top: 14px;
}
.choose-entry {
  margin: auto;
  width: min(430px, 92vw);
  padding: 22px;
  background: var(--bg);
  border: 1px solid var(--app-border);
  color: var(--text);
  border-radius: 16px;
}
.choose-entry::backdrop {
  background: #1116;
}
.choose-entry button,
.choose-entry input,
.choose-entry select {
  display: block;
  margin-top: 12px;
  background: var(--surface);
  color: inherit;
  text-align: left;
  width: 100%;
  padding: 10px;
  border-radius: 7px;
}
.choose-entry button:hover,
.choose-entry button[type="submit"] {
  background: var(--tint);
  color: var(--focus);
  cursor: pointer;
}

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

.research-folder span {
  text-overflow: ellipsis;
  white-space: nowrap;
  overflow: hidden;
}
.research-folder.chosen,
.agent-toggle.chosen {
  color: var(--focus);
  background: var(--surface);
}
.chat-heading {
  margin-top: 16px;
}
.agent-toggle,
.context-line select,
.context-line button,
.research-notice {
  display: flex;
  align-items: center;
  gap: 6px;
  border: 0;
  border-radius: 8px;
  color: var(--text-muted);
  background: var(--surface);
  padding: 7px 10px;
  font-size: 13px;
  cursor: pointer;
}
.agent-toggle:hover,
.context-line button:hover {
  background: var(--surface-hover);
}
.research-notice {
  position: fixed;
  bottom: 22px;
  left: 50%;
  transform: translateX(-50%);
  z-index: 300;
  max-width: 80vw;
  padding: 12px 18px;
  color: var(--text);
  border: 1px solid var(--app-border-strong);
  box-shadow: 0 5px 25px #0004;
}
.context-line {
  display: flex;
  align-items: center;
  gap: 5px;
  overflow: auto;
  margin-bottom: 5px;
  font-size: 12px;
  white-space: nowrap;
  color: var(--text-subtle);
}
.context-line button {
  flex: 0 0 auto;
  font-size: 12px;
  max-width: 240px;
  overflow: hidden;
  padding: 6px 9px;
}
.context-line span {
  margin-left: auto;
}
.docked .codex-welcome h1 {
  font-size: 23px;
}
.docked .codex-composer-dock {
  padding: 0 12px;
  bottom: 12px;
}
.docked .codex-event-stream {
  padding: 12px;
}
.docked .codex-context-chip.machine,
.docked .codex-native-label,
.docked .codex-tray-working,
.docked .codex-send-label {
  display: none;
}
.docked .codex-context-tray {
  width: 98%;
}
.docked .codex-context-chip.project {
  min-width: 0;
  flex: 1;
}
.docked .codex-context-chip.project span {
  max-width: 96px;
}
.docked .codex-halftone {
  width: 100%;
}
</style>

<style src="./styles/desk.css"></style>
