<script setup lang="ts">
import WritingRail from "./WritingRail.vue";
import PaperChanges from "./PaperChanges.vue";
import ChapterHistory from "./ChapterHistory.vue";
import type { Heading } from "./outline";
import { insertion } from "@/composables/useWriting";
import { readBytes, report, type Asset } from "@/composables/useResearch";
import { vModal } from "@/composables/modal";
import { shortcutModifier } from "../../lib/platform";
import {
  computed,
  nextTick,
  onBeforeUnmount,
  onMounted,
  ref,
  watch,
} from "vue";
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { open, save } from "@tauri-apps/plugin-dialog";
import {
  Download,
  FileCode2,
  ScanText,
  PanelRight,
  Ellipsis,
  Check,
  CircleAlert,
  ImagePlus,
  ListChecks,
  LoaderCircle,
  Play,
  ScrollText,
  Sparkles,
  Square,
  TriangleAlert,
  X,
} from "lucide-vue-next";
import { Button } from "@/components/ui/button";
import WindowWorkspace from "@/components/workspace/WindowWorkspace.vue";
import WorkspaceDragHandle from "@/components/workspace/WorkspaceDragHandle.vue";
import type { WorkspaceWindowDefinition } from "@/components/workspace/context";
import LatexAssetPreview from "./LatexAssetPreview.vue";
import LatexChatPane from "./LatexChatPane.vue";
import LatexEditor from "./LatexEditor.vue";
import LatexFileTree from "./LatexFileTree.vue";
import LatexPreviewPane from "./LatexPreviewPane.vue";
import LatexProjectHome from "./LatexProjectHome.vue";
import { isAssetFile } from "./fileTree";
import {
  assetExtensionFromFileName,
  buildLatexImageSnippet,
  clearDraggingAssetPaths,
  defaultImageInsertOptions,
  getDraggingAssetPaths,
  imageExtensionFromFileName,
  imageExtensionFromMime,
  isInsertableImagePath,
} from "./imageInsert";
import type {
  LatexBuildProgressPayload,
  LatexBuildResult,
  LatexChatResponse,
  LatexCompileFixProposal,
  LatexCompletionContext,
  LatexDiagnostic,
  LatexEditProposal,
  LatexFileNode,
  LatexForwardSync,
  LatexImageInsertOptions,
  LatexProject,
  LatexProjectSummary,
  LatexReverseSync,
  LatexTextRange,
  LatexTreeChange,
} from "./types";

type CodexPermissionMode =
  | "default"
  | "read-only"
  | "workspace"
  | "danger-full-access";

interface DeltaPayload {
  delta: string;
  kind: string;
  thread_id?: string | null;
  workspace_id?: string | null;
}

interface ProgressPayload {
  step_text: string;
  thread_id?: string | null;
  workspace_id?: string | null;
}

const props = withDefaults(
  defineProps<{
    documentPending?: boolean;
    active?: boolean;
    compact?: boolean;
    permissionMode?: CodexPermissionMode;
  }>(),
  {
    permissionMode: "default",
  },
);

const latexWindows: WorkspaceWindowDefinition[] = [
  {
    id: "editor",
    title: "LaTeX 编辑器",
    shortLabel: "编辑器",
    minWidth: 420,
    defaultWeight: 47,
  },
  {
    id: "preview",
    title: "编译预览",
    shortLabel: "预览",
    minWidth: 300,
    defaultWeight: 53,
  },
  {
    id: "chat",
    title: "论文写作对话",
    shortLabel: "对话",
    minWidth: 270,
    defaultWeight: 35,
  },
];

const windowWorkspace = ref<InstanceType<typeof WindowWorkspace> | null>(null);
const editorRef = ref<InstanceType<typeof LatexEditor> | null>(null);
const previewRef = ref<InstanceType<typeof LatexPreviewPane> | null>(null);
const chatPane = ref<InstanceType<typeof LatexChatPane> | null>(null);

const projects = ref<LatexProjectSummary[]>([]);
const project = ref<LatexProject | null>(null);
const activeFilePath = ref("");
const editorContent = ref("");
const savedContent = ref("");
const editorLoading = ref(false);
const saving = ref(false);
const building = ref(false);
const statusMessage = ref("准备就绪");
const statusKind = ref<"idle" | "working" | "success" | "error">("idle");
const diagnostics = ref<LatexDiagnostic[]>([]);
const buildLog = ref<string[]>([]);
const diagnosticsOpen = ref(false);
const diagnosticTab = ref<"problems" | "log">("problems");
const previewPath = ref<string | null>(null);
const previewRevision = ref(0);
const offline = ref(
  window.localStorage.getItem("scibento.latexOffline") === "true",
);
const completionContext = ref<LatexCompletionContext>({
  citations: [],
  labels: [],
  assets: [],
});
const homeVisible = ref(true);
const homeLoading = ref(true);
const homeBusy = ref(false);
const homeError = ref("");
const activeAssetPath = ref("");
const imageActionBusy = ref(false);
const externalDropActive = ref(false);
const compileFixOpen = ref(false);
const compileFixLoading = ref(false);
const compileFixError = ref("");
const compileFixProposal = ref<LatexCompileFixProposal | null>(null);
const lastCompileEntry = ref("");
const hiddenPaneIds = ref<string[]>(["chat"]);
const tools = ref<HTMLDetailsElement>();
const saveError = ref("");
async function reloadFromDisk() {
  if (!project.value || saving.value) return;
  if (
    dirty.value &&
    !window.confirm("放弃当前文件未保存的更改，重新读取磁盘内容？")
  )
    return;
  const path = activeFilePath.value;
  const before = editorContent.value;
  try {
    const content = await invoke<string>("read_latex_file", {
      projectId: project.value.id,
      path,
    });
    if (path !== activeFilePath.value || before !== editorContent.value) return;
    clearDraft(project.value.id, path, before);
    editorContent.value = savedContent.value = content;
    saveError.value = "";
    setStatus("已重新载入", "success");
  } catch (e) {
    saveError.value = errorMessage(e);
  }
}

function texFiles(nodes: LatexFileNode[]): string[] {
  return nodes.flatMap((n) =>
    n.kind === "file"
      ? /\.tex$/i.test(n.path)
        ? [n.path]
        : []
      : texFiles(n.children),
  );
}
function selectMain(event: Event) {
  const select = event.target as HTMLSelectElement;
  emitWorkspace("entry", select.value);
  select.value = project.value?.mainFile || "";
  if (tools.value) tools.value.open = false;
}
function lineMenu(event: MouseEvent) {
  const line = (event.target as Element).closest(
    ".cm-lineNumbers .cm-gutterElement",
  );
  if (!line || !tools.value || !previewPath.value) return;
  const row = Number(line.textContent);
  if (!row) return;
  event.preventDefault();
  editorRef.value?.goToLine(row);
  tools.value.open = true;
}
function dismissTools(event: Event) {
  if (
    event.target instanceof Element &&
    event.target.closest('[title="更多操作"]')
  )
    return;
  if (tools.value && !tools.value.contains(event.target as Node))
    tools.value.open = false;
}
const chatMessages = ref<
  Array<{ id: number; role: "user" | "assistant"; content: string }>
>([]);
const chatInput = ref("");
const chatRunning = ref(false);
const chatStatusText = ref("");
const chatThreadId = ref<string | null>(null);
const activeChatStreamId = ref<number | null>(null);
let nextChatMessageId = 1;
let chatGeneration = 0;

let saveTimer = 0;
let savePromise: Promise<boolean> | null = null;
let unlistenBuild: UnlistenFn | null = null;
let unlistenDelta: UnlistenFn | null = null;
let unlistenProgress: UnlistenFn | null = null;

const dirty = computed(
  () =>
    Boolean(activeFilePath.value) && editorContent.value !== savedContent.value,
);
const selectedTreePath = computed(
  () => activeAssetPath.value || activeFilePath.value,
);
const errorCount = computed(
  () => diagnostics.value.filter((item) => item.severity === "error").length,
);
const warningCount = computed(
  () => diagnostics.value.filter((item) => item.severity === "warning").length,
);
const canRequestCompileFix = computed(
  () =>
    !building.value &&
    Boolean(project.value) &&
    (diagnostics.value.length > 0 ||
      buildLog.value.length > 0 ||
      statusKind.value === "error"),
);
function errorCode(error: unknown): string {
  if (
    typeof error === "object" &&
    error !== null &&
    "code" in error &&
    typeof error.code === "string"
  ) {
    return error.code;
  }
  return "";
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

function setStatus(
  message: string,
  kind: "idle" | "working" | "success" | "error" = "idle",
) {
  statusMessage.value = message;
  statusKind.value = kind;
}

function findNode(nodes: LatexFileNode[], path: string): LatexFileNode | null {
  for (const node of nodes) {
    if (node.path === path) {
      return node;
    }
    const nested = findNode(node.children, path);
    if (nested) {
      return nested;
    }
  }
  return null;
}

function treeContains(nodes: LatexFileNode[], path: string): boolean {
  return Boolean(findNode(nodes, path));
}

function storeProjectSummary(summary: LatexProjectSummary) {
  const index = projects.value.findIndex((item) => item.id === summary.id);
  if (index >= 0) {
    projects.value.splice(index, 1, summary);
  } else {
    projects.value.unshift(summary);
  }
  projects.value.sort((left, right) => right.updatedAt - left.updatedAt);
}

function updateProjectSummary(payload: LatexProject) {
  storeProjectSummary({
    id: payload.id,
    name: payload.name,
    template: payload.template,
    updatedAt: payload.updatedAt,
    rootPath: payload.rootPath,
    isExternal: payload.isExternal,
  });
}

const pdfCurrent = ref(false),
  pdfBusy = ref(false),
  reviewOpen = ref(false),
  pendingReviews = ref(0);
const previewStatus = computed(() =>
  building.value
    ? "编译中"
    : pdfCurrent.value
      ? "导出 PDF"
      : statusKind.value === "error"
        ? "上次结果"
        : "待更新",
);
let freshness = 0;
async function checkPreview() {
  const ticket = ++freshness,
    id = project.value?.id;
  pdfCurrent.value = false;
  if (!id || !previewPath.value || dirty.value || building.value) return;
  try {
    const ok = await invoke<boolean>("paper_pdf", {
      projectId: id,
      destination: null,
    });
    if (ticket === freshness && !dirty.value) pdfCurrent.value = ok;
  } catch (e) {
    setStatus(errorMessage(e), "error");
  }
}
watch(
  [previewRevision, building, dirty, () => project.value?.files],
  () => void checkPreview(),
);
async function exportPdf() {
  const p = project.value;
  if (!p || pdfBusy.value || !pdfCurrent.value) return;
  pdfBusy.value = true;
  try {
    const destination = await save({
      defaultPath: p.name.replace(/[\\/:*?"<>|]/g, "-") + ".pdf",
      filters: [{ name: "PDF", extensions: ["pdf"] }],
    });
    if (!destination) return;
    if (
      dirty.value ||
      !pdfCurrent.value ||
      project.value?.id !== p.id ||
      !(await invoke<boolean>("paper_pdf", { projectId: p.id, destination }))
    ) {
      pdfCurrent.value = false;
      report("内容已更新，请重新编译后导出");
      return;
    }
    setStatus("PDF 已导出", "success");
  } catch (e) {
    report(errorMessage(e));
  } finally {
    pdfBusy.value = false;
  }
}
async function refreshReviews() {
  const id = project.value?.id;
  if (!id) return;
  try {
    const rows = await invoke<{ state: string }[]>("paper_reviews", {
      projectId: id,
    });
    if (id === project.value?.id)
      pendingReviews.value = rows.filter((r) =>
        ["pending", "applying", "undoing"].includes(r.state),
      ).length;
  } catch (e) {
    report(errorMessage(e));
  }
}
watch(() => project.value?.id, refreshReviews);
async function reviewSaved(refresh: boolean) {
  reviewOpen.value = false;
  await refreshReviews();
  if (refresh && project.value) {
    window.dispatchEvent(
      new CustomEvent("paper:changed", { detail: project.value.rootPath }),
    );
  }
}
async function syncWorkspace(e: Event) {
  const p = project.value;
  if (!p || p.rootPath !== (e as CustomEvent).detail) return;
  pdfCurrent.value = false;
  if (dirty.value || saving.value || building.value) {
    saveError.value = "工程已更新，当前修改已保留。请核对后重新载入。";
    return;
  }
  await openProject(p.id, activeFilePath.value);
}
function onReview(e: Event) {
  if ((e as CustomEvent).detail === project.value?.id) void refreshReviews();
}
onMounted(() => window.addEventListener("paper:review", onReview));
onBeforeUnmount(() => window.removeEventListener("paper:review", onReview));
function focusPreview() {
  if (props.active) void checkPreview();
}
onMounted(() => {
  window.addEventListener("paper:changed", syncWorkspace);
  window.addEventListener("focus", focusPreview);
});
onBeforeUnmount(() => {
  window.removeEventListener("paper:changed", syncWorkspace);
  window.removeEventListener("focus", focusPreview);
});

const draftKey = (id: string, path: string) =>
  "paper.recovery." + id + "/" + path;
const recovery = ref<string>();
function clearDraft(id: string, path: string, content: string) {
  const key = draftKey(id, path);
  if (localStorage.getItem(key) === content) localStorage.removeItem(key);
}
async function recoverDraft(use: boolean) {
  if (!project.value || recovery.value === undefined) return;
  const text = recovery.value;
  if (use) {
    const path = activeFilePath.value;
    try {
      await invoke("save_chapter_version", {
        projectId: project.value.id,
        path,
        expected: savedContent.value,
        name: "恢复草稿前",
      });
    } catch (e) {
      return report(errorMessage(e));
    }
    if (path !== activeFilePath.value || text !== recovery.value) return;
    editorContent.value = text;
  } else clearDraft(project.value.id, activeFilePath.value, text);
  recovery.value = undefined;
}
function editSource(text: string) {
  if (!project.value || editorLoading.value || recovery.value !== undefined)
    return;
  const key = draftKey(project.value.id, activeFilePath.value);
  try {
    if (text === savedContent.value) localStorage.removeItem(key);
    else localStorage.setItem(key, text);
  } catch {
    setStatus("草稿存储空间不足，正在保存到磁盘", "error");
  }
  editorContent.value = text;
}
function scheduleSave() {
  if (saveTimer) {
    window.clearTimeout(saveTimer);
  }
  saveTimer = window.setTimeout(() => {
    saveTimer = 0;
    void saveCurrent();
  }, 800);
}

async function saveCurrent(): Promise<boolean> {
  while (savePromise) {
    await savePromise;
  }

  if (
    !project.value ||
    !activeFilePath.value ||
    editorLoading.value ||
    editorContent.value === savedContent.value
  ) {
    return true;
  }
  if (saveTimer) {
    window.clearTimeout(saveTimer);
    saveTimer = 0;
  }

  const projectId = project.value.id;
  const path = activeFilePath.value;
  const content = editorContent.value;
  saving.value = true;
  savePromise = (async () => {
    try {
      await invoke("write_latex_file", {
        projectId,
        path,
        content,
        expectedContent: savedContent.value,
      });
      clearDraft(projectId, path, content);
      if (activeFilePath.value === path) {
        savedContent.value = content;
        if (editorContent.value !== savedContent.value) {
          scheduleSave();
        }
      }
      void refreshCompletionContext();
      saveError.value = "";
      setStatus("已保存", "success");
      return true;
    } catch (error) {
      saveError.value = errorMessage(error);
      setStatus(saveError.value, "error");
      return false;
    } finally {
      saving.value = false;
      savePromise = null;
    }
  })();
  const success = await savePromise;
  if (success && dirty.value && activeFilePath.value === path)
    return saveCurrent();
  return success;
}

async function refreshCompletionContext() {
  if (!project.value) {
    return;
  }
  try {
    completionContext.value = await invoke<LatexCompletionContext>(
      "get_latex_completion_context",
      { projectId: project.value.id },
    );
  } catch {
    // Completion context is auxiliary; editing must remain available if scanning fails.
  }
}

let fileRequest = 0;
async function openAsset(path: string) {
  if (!project.value) {
    return;
  }
  if (dirty.value && activeFilePath.value && path !== activeFilePath.value) {
    const saved = await saveCurrent();
    if (!saved) {
      return;
    }
  }
  if (saveTimer) {
    window.clearTimeout(saveTimer);
    saveTimer = 0;
  }
  fileRequest++;
  activeAssetPath.value = path;
  editorLoading.value = false;
  setStatus("资源预览", "idle");
}

async function openFile(path: string) {
  if (!project.value) {
    return;
  }
  const node = findNode(project.value.files, path);
  if (node && node.kind !== "file") {
    return;
  }
  if (isAssetFile(path)) {
    await openAsset(path);
    return;
  }
  if (dirty.value && activeFilePath.value && path !== activeFilePath.value) {
    const saved = await saveCurrent();
    if (!saved) {
      return;
    }
  }
  const request = ++fileRequest;
  if (path === activeFilePath.value) {
    editorLoading.value = false;
    activeAssetPath.value = "";
    return;
  }
  if (saveTimer) {
    window.clearTimeout(saveTimer);
    saveTimer = 0;
  }
  activeAssetPath.value = "";
  editorLoading.value = true;
  try {
    const content = await invoke<string>("read_latex_file", {
      projectId: project.value.id,
      path,
    });
    if (request !== fileRequest) return;
    activeFilePath.value = path;
    saveError.value = "";
    const draft = localStorage.getItem(draftKey(project.value.id, path));
    recovery.value = draft !== null && draft !== content ? draft : undefined;
    clearDraft(project.value.id, path, content);
    editorContent.value = content;
    savedContent.value = content;
    setStatus("已打开", "idle");
    await nextTick();
  } catch (error) {
    if (request === fileRequest) setStatus(errorMessage(error), "error");
  } finally {
    if (request === fileRequest) editorLoading.value = false;
  }
}

async function handleTreeOpen(node: LatexFileNode) {
  if (node.kind !== "file") {
    return;
  }
  if (isAssetFile(node.path)) {
    await openAsset(node.path);
  } else {
    await openFile(node.path);
  }
}

async function openProject(
  projectId: string,
  preferredPath?: string,
): Promise<boolean> {
  if (building.value) {
    return false;
  }
  if (dirty.value) {
    const saved = await saveCurrent();
    if (!saved) {
      return false;
    }
  }
  setStatus("正在打开项目", "working");
  try {
    const payload = await invoke<LatexProject>("open_latex_project", {
      projectId,
    });
    fileRequest++;
    const previousId = project.value?.id;
    const switchingProject = previousId !== payload.id;
    if (switchingProject) {
      chatGeneration += 1;
      chatMessages.value = [];
      chatInput.value = "";
      chatThreadId.value = null;
      activeChatStreamId.value = null;
      chatRunning.value = false;
      chatStatusText.value = "";
      lastCompileEntry.value = "";
    }
    if (dirty.value) {
      saveError.value = "加载期间存在新修改，已保留当前内容";
      return false;
    }
    project.value = payload;
    if (switchingProject) {
      hiddenPaneIds.value =
        localStorage.getItem("latex.preview." + payload.id) === "false"
          ? ["preview", "chat"]
          : ["chat"];
    }
    window.localStorage.setItem("scibento.latexProject", payload.id);
    updateProjectSummary(payload);
    previewPath.value = payload.pdfPath;
    previewRevision.value = payload.lastCompiledAt ?? Date.now();
    diagnostics.value = [];
    buildLog.value = [];
    const previousPath = selectedTreePath.value;
    const keepPath =
      !switchingProject && treeContains(payload.files, previousPath)
        ? previousPath
        : "";
    const nextPath =
      preferredPath && treeContains(payload.files, preferredPath)
        ? preferredPath
        : keepPath || payload.mainFile;
    activeAssetPath.value = "";
    activeFilePath.value = "";
    editorContent.value = "";
    savedContent.value = "";
    if (isAssetFile(nextPath)) {
      if (payload.mainFile) {
        await openFile(payload.mainFile);
      }
      await openAsset(nextPath);
    } else {
      await openFile(nextPath);
    }
    await refreshCompletionContext();
    homeVisible.value = false;
    homeError.value = "";
    setStatus("准备就绪", "idle");
    return true;
  } catch (error) {
    const message = errorMessage(error);
    setStatus(message, "error");
    homeError.value = message;
    return false;
  }
}

async function bootstrap() {
  homeLoading.value = true;
  homeError.value = "";
  try {
    const list = await invoke<LatexProjectSummary[]>("writing_catalog");
    projects.value = list;
  } catch (error) {
    const message = errorMessage(error);
    homeError.value = message;
    setStatus(message, "error");
  } finally {
    homeLoading.value = false;
  }
}

async function withHomeBusy(task: () => Promise<void>) {
  if (homeBusy.value) {
    return;
  }
  homeBusy.value = true;
  homeError.value = "";
  try {
    await task();
  } catch (error) {
    const message = errorMessage(error);
    homeError.value = message;
    setStatus(message, "error");
  } finally {
    homeBusy.value = false;
  }
}

const emitWorkspace = defineEmits<{
  entry: [file: string];
  settings: [];
  attach: [a: Asset];
  "open-asset": [a: Asset];
  create: [];
  browse: [];
  "open-existing": [id: string];
  "project-list": [];
}>();
function openProjectFromHome(projectId: string) {
  emitWorkspace("open-existing", projectId);
}
function loadFromHome(projectId: string) {
  void withHomeBusy(async () => {
    await openProject(
      projectId,
      localStorage.getItem("desk.tex." + projectId) || undefined,
    );
  });
}

function openProjectFolder(path: string, file?: string) {
  void withHomeBusy(async () => {
    const summary = await invoke<LatexProjectSummary>("open_latex_folder", {
      path,
    });
    storeProjectSummary(summary);
    await openProject(summary.id, file);
  });
}

async function revealProjectFolder(projectId: string) {
  try {
    await invoke("open_latex_project_folder", { projectId });
  } catch (error) {
    const message = errorMessage(error);
    homeError.value = message;
    setStatus(message, "error");
  }
}

function createProject(request: {
  name: string;
  template: "zh_article" | "en_article" | "thesis";
  parentPath: string;
}) {
  void withHomeBusy(async () => {
    const summary = await invoke<LatexProjectSummary>("create_latex_project", {
      name: request.name,
      template: request.template,
      parentPath: request.parentPath,
    });
    storeProjectSummary(summary);
    await openProject(summary.id);
  });
}

function importProjectArchive(sourcePath: string) {
  void withHomeBusy(async () => {
    const summary = await invoke<LatexProjectSummary>("import_latex_project", {
      sourcePath,
      name: null,
    });
    storeProjectSummary(summary);
    await openProject(summary.id);
  });
}

function closePane(id: string) {
  if (!latexWindows.some((window) => window.id === id)) {
    return;
  }
  if (!hiddenPaneIds.value.includes(id)) {
    hiddenPaneIds.value = [...hiddenPaneIds.value, id];
  }
}

async function openPane(id: string) {
  if (!latexWindows.some((window) => window.id === id)) {
    return;
  }
  hiddenPaneIds.value = hiddenPaneIds.value.filter(
    (hiddenId) => hiddenId !== id,
  );
  await nextTick();
  windowWorkspace.value?.activate(id);
  if (id === "chat") {
    chatPane.value?.focusInput();
  } else if (id === "editor") {
    editorRef.value?.focus();
  }
}

function resetChat() {
  if (chatRunning.value) {
    return;
  }
  chatGeneration += 1;
  chatMessages.value = [];
  chatInput.value = "";
  chatThreadId.value = null;
  activeChatStreamId.value = null;
  chatStatusText.value = "";
  chatPane.value?.focusInput();
}

async function sendChat() {
  const projectId = project.value?.id;
  const message = chatInput.value.trim();
  if (!projectId || !message || chatRunning.value) {
    return;
  }
  const generation = chatGeneration;
  chatMessages.value.push({
    id: nextChatMessageId++,
    role: "user",
    content: message,
  });
  chatInput.value = "";
  activeChatStreamId.value = null;
  chatRunning.value = true;
  chatStatusText.value = "";
  try {
    const response = await invoke<LatexChatResponse>("run_latex_chat", {
      request: {
        projectId,
        threadId: chatThreadId.value,
        message,
        permissionMode: props.permissionMode,
      },
    });
    if (generation !== chatGeneration || project.value?.id !== projectId) {
      return;
    }
    chatThreadId.value = response.threadId;
    const streamed = chatMessages.value.find(
      (item) => item.id === activeChatStreamId.value,
    );
    if (streamed) {
      streamed.content = response.answer;
      activeChatStreamId.value = null;
    } else {
      chatMessages.value.push({
        id: nextChatMessageId++,
        role: "assistant",
        content: response.answer,
      });
    }
  } catch (error) {
    if (generation === chatGeneration && project.value?.id === projectId) {
      if (errorCode(error) === "latex_chat_thread_reset") {
        chatThreadId.value = null;
      }
      const streamed = chatMessages.value.find(
        (item) => item.id === activeChatStreamId.value,
      );
      if (streamed) {
        streamed.content += `\n\n**请求未能完成**\n\n${errorMessage(error)}`;
        activeChatStreamId.value = null;
      } else {
        chatMessages.value.push({
          id: nextChatMessageId++,
          role: "assistant",
          content: `**请求未能完成**\n\n${errorMessage(error)}`,
        });
      }
    }
  } finally {
    if (generation === chatGeneration) {
      chatRunning.value = false;
      chatStatusText.value = "";
      await nextTick();
      chatPane.value?.focusInput();
    }
  }
}

function handleChatProgress(payload: ProgressPayload) {
  const currentProject = project.value;
  if (
    !currentProject ||
    !chatRunning.value ||
    !payload.step_text ||
    payload.workspace_id !== `latex-chat-${currentProject.id.slice(0, 44)}`
  ) {
    return;
  }
  if (!payload.step_text.startsWith("Codex · ")) {
    chatStatusText.value = payload.step_text;
  }
}

function handleChatDelta(payload: DeltaPayload) {
  const currentProject = project.value;
  if (
    !currentProject ||
    !chatRunning.value ||
    payload.kind !== "assistant" ||
    !payload.delta ||
    payload.workspace_id !== `latex-chat-${currentProject.id.slice(0, 44)}`
  ) {
    return;
  }
  const existing = chatMessages.value.find(
    (message) => message.id === activeChatStreamId.value,
  );
  if (existing) {
    existing.content += payload.delta;
    return;
  }
  const id = nextChatMessageId++;
  activeChatStreamId.value = id;
  chatMessages.value.push({
    id,
    role: "assistant",
    content: payload.delta,
  });
}

async function exportProject() {
  if (!project.value || building.value) {
    return;
  }
  if (!(await saveCurrent())) {
    return;
  }
  try {
    const safeName = project.value.name.replace(/[\\/:*?"<>|]/g, "-");
    const destination = await save({
      defaultPath: `${safeName}.texproj.zip`,
      filters: [
        {
          name: "SciBento LaTeX 项目",
          extensions: ["zip"],
        },
      ],
    });
    if (!destination) {
      return;
    }
    setStatus("正在导出项目", "working");
    await invoke("export_latex_project", {
      projectId: project.value.id,
      destinationPath: destination,
    });
    setStatus("项目压缩包已导出", "success");
  } catch (error) {
    setStatus(errorMessage(error), "error");
  }
}

async function handleTreeChanged(change: LatexTreeChange) {
  if (!project.value) {
    return;
  }
  const previousSelected = selectedTreePath.value;
  const previousEditorFile = activeFilePath.value;
  try {
    const payload = await invoke<LatexProject>("open_latex_project", {
      projectId: project.value.id,
    });
    project.value = payload;
    previewPath.value = payload.pdfPath;
    updateProjectSummary(payload);
    const nextPath =
      change.openPath && treeContains(payload.files, change.openPath)
        ? change.openPath
        : treeContains(payload.files, previousSelected)
          ? previousSelected
          : treeContains(payload.files, previousEditorFile)
            ? previousEditorFile
            : payload.mainFile;
    if (isAssetFile(nextPath)) {
      if (
        !activeFilePath.value ||
        !treeContains(payload.files, activeFilePath.value)
      ) {
        await openFile(payload.mainFile);
      }
      await openAsset(nextPath);
    } else {
      activeAssetPath.value = "";
      await openFile(nextPath);
    }
    await refreshCompletionContext();
    if (change.updatedReferences) {
      setStatus(
        `已同步更新 ${change.updatedReferences} 处 LaTeX 引用`,
        "success",
      );
    }
  } catch (error) {
    setStatus(errorMessage(error), "error");
  }
}

function handleTreeError(message: string) {
  setStatus(message, "error");
}

async function reloadProjectAfterImageMutation(): Promise<LatexProject | null> {
  if (!project.value) {
    return null;
  }
  const payload = await invoke<LatexProject>("open_latex_project", {
    projectId: project.value.id,
  });
  project.value = payload;
  previewPath.value = payload.pdfPath;
  updateProjectSummary(payload);
  await refreshCompletionContext();
  return payload;
}

async function insertImageOptions(
  options: LatexImageInsertOptions,
  range?: LatexTextRange,
): Promise<boolean> {
  if (!project.value || !isInsertableImagePath(options.path)) {
    return false;
  }
  if (!activeFilePath.value) {
    await openFile(project.value.mainFile);
  }
  if (!activeFilePath.value) {
    setStatus("请先打开一个 .tex 文件", "error");
    return false;
  }
  const snippet = buildLatexImageSnippet(options);
  const inserted =
    editorRef.value?.insertBlock(snippet.code, range, snippet.focusText) ??
    false;
  if (!inserted) {
    setStatus("编辑器尚未准备好，请稍后重试", "error");
    return false;
  }
  activeAssetPath.value = "";
  setStatus("已插入图片", "success");
  return true;
}

async function insertImageFromPreview(options: LatexImageInsertOptions) {
  if (imageActionBusy.value || building.value) {
    return;
  }
  imageActionBusy.value = true;
  try {
    await insertImageOptions(options);
  } finally {
    imageActionBusy.value = false;
  }
}

async function insertImportedImages(paths: string[], range?: LatexTextRange) {
  const uniquePaths = Array.from(new Set(paths.filter(isInsertableImagePath)));
  if (!uniquePaths.length || !project.value) {
    return;
  }
  if (!activeFilePath.value) {
    await openFile(project.value.mainFile);
  }
  await nextTick();
  for (let index = 0; index < uniquePaths.length; index += 1) {
    const snippet = buildLatexImageSnippet(
      defaultImageInsertOptions(uniquePaths[index]),
    );
    editorRef.value?.insertBlock(
      snippet.code,
      index === 0 ? range : undefined,
      snippet.focusText,
    );
  }
  activeAssetPath.value = "";
  setStatus(
    uniquePaths.length === 1
      ? "已插入 1 张图片"
      : `已插入 ${uniquePaths.length} 张图片`,
    "success",
  );
}

async function importImagesAndInsert(sourcePaths: string[]) {
  if (
    !project.value ||
    building.value ||
    imageActionBusy.value ||
    !sourcePaths.length
  ) {
    return;
  }
  imageActionBusy.value = true;
  try {
    const imported: string[] = [];
    let reused = 0;
    for (const sourcePath of sourcePaths) {
      const path = await invoke<string>("import_latex_asset", {
        projectId: project.value.id,
        directory: "figures",
        sourcePath,
      });
      if (treeContains(project.value.files, path)) {
        reused += 1;
      }
      imported.push(path);
    }
    await reloadProjectAfterImageMutation();
    await insertImportedImages(imported);
    if (reused > 0) {
      setStatus(
        `已插入 ${new Set(imported).size} 张图片，复用 ${reused} 个重复资源`,
        "success",
      );
    }
  } catch (error) {
    setStatus(errorMessage(error), "error");
  } finally {
    imageActionBusy.value = false;
  }
}

async function chooseImageToInsert() {
  if (!project.value || building.value || imageActionBusy.value) {
    return;
  }
  try {
    const selected = await open({
      multiple: true,
      directory: false,
      filters: [
        {
          name: "可插入图片",
          extensions: ["png", "jpg", "jpeg", "pdf"],
        },
      ],
      title: "选择要插入的图片",
    });
    const paths = (
      Array.isArray(selected) ? selected : selected ? [selected] : []
    ).filter((path): path is string => typeof path === "string");
    if (paths.length) {
      await importImagesAndInsert(paths);
    }
  } catch (error) {
    setStatus(errorMessage(error), "error");
  }
}

async function handleEditorImagePaste(payload: {
  file: File;
  range: LatexTextRange;
}) {
  if (!project.value || building.value || imageActionBusy.value) {
    return;
  }
  const extension = imageExtensionFromMime(payload.file.type);
  if (!extension) {
    setStatus("剪贴板图片仅支持 PNG 或 JPG", "error");
    return;
  }
  imageActionBusy.value = true;
  try {
    const stored = await storeBrowserFile(payload.file, extension, "pasted");
    await reloadProjectAfterImageMutation();
    await insertImportedImages([stored.path], payload.range);
    if (stored.reused) {
      setStatus("已复用项目中的相同图片并插入", "success");
    }
  } catch (error) {
    setStatus(errorMessage(error), "error");
  } finally {
    imageActionBusy.value = false;
  }
}

async function storeBrowserFile(
  file: File,
  extension: string,
  fallbackBase: string,
  directory = "figures",
): Promise<{ path: string; reused: boolean }> {
  if (!project.value) {
    throw new Error("当前没有打开的论文项目");
  }
  const originalName = file.name?.trim() ?? "";
  const fileName = /\.(png|jpe?g|pdf|eps)$/i.test(originalName)
    ? originalName
    : `${fallbackBase}-${Date.now()}.${extension}`;
  const bytes = Array.from(new Uint8Array(await file.arrayBuffer()));
  const path = await invoke<string>("save_latex_asset_bytes", {
    projectId: project.value.id,
    directory,
    fileName,
    bytes,
  });
  return {
    path,
    reused: treeContains(project.value.files, path),
  };
}

async function storeArbitraryFile(
  file: File,
  directory: string,
): Promise<string> {
  if (!project.value) {
    throw new Error("当前没有打开的论文项目");
  }
  const fileName = file.name?.trim() || `dropped-${Date.now()}`;
  const bytes = Array.from(new Uint8Array(await file.arrayBuffer()));
  return invoke<string>("save_latex_project_file_bytes", {
    projectId: project.value.id,
    directory,
    fileName,
    bytes,
  });
}

async function handleTreeFileDrop(payload: {
  files: File[];
  directory: string;
}) {
  if (!project.value || building.value || imageActionBusy.value) {
    return;
  }
  if (!payload.files.length) {
    return;
  }
  imageActionBusy.value = true;
  try {
    const imported: string[] = [];
    let reused = 0;
    for (const file of payload.files) {
      const extension = assetExtensionFromFileName(file.name);
      if (extension) {
        const stored = await storeBrowserFile(
          file,
          extension,
          "dropped",
          payload.directory,
        );
        imported.push(stored.path);
        if (stored.reused) {
          reused += 1;
        }
      } else {
        imported.push(await storeArbitraryFile(file, payload.directory));
      }
    }
    await reloadProjectAfterImageMutation();
    if (imported[0] && isAssetFile(imported[0])) {
      await openAsset(imported[0]);
    }
    const count = new Set(imported).size;
    setStatus(
      reused > 0
        ? `已导入 ${count} 个资源，复用 ${reused} 个重复文件`
        : `已导入 ${count} 个文件到 ${payload.directory || "项目根目录"}`,
      "success",
    );
  } catch (error) {
    setStatus(errorMessage(error), "error");
  } finally {
    imageActionBusy.value = false;
  }
}

function closeCompileFix() {
  compileFixOpen.value = false;
  compileFixLoading.value = false;
  compileFixError.value = "";
  compileFixProposal.value = null;
}

async function requestCompileFix() {
  if (
    !project.value ||
    building.value ||
    compileFixLoading.value ||
    !(await saveCurrent())
  ) {
    return;
  }
  compileFixOpen.value = true;
  compileFixLoading.value = true;
  compileFixError.value = "";
  compileFixProposal.value = null;
  try {
    const compileEntry =
      lastCompileEntry.value &&
      treeContains(project.value.files, lastCompileEntry.value)
        ? lastCompileEntry.value
        : project.value.mainFile;
    compileFixProposal.value = await invoke<LatexCompileFixProposal>(
      "propose_latex_compile_fix",
      {
        request: {
          projectId: project.value.id,
          mainFile: compileEntry,
          diagnostics: diagnostics.value,
          log: buildLog.value.slice(-400),
          permissionMode: props.permissionMode,
        },
      },
    );
  } catch (error) {
    compileFixError.value = errorMessage(error);
  } finally {
    compileFixLoading.value = false;
  }
}

async function applyCompileFix() {
  const proposal = compileFixProposal.value;
  if (
    !proposal ||
    !project.value ||
    building.value ||
    compileFixLoading.value
  ) {
    return;
  }
  compileFixLoading.value = true;
  compileFixError.value = "";
  try {
    if (!(await saveCurrent())) {
      return;
    }
    await invoke("apply_latex_compile_fix", {
      projectId: project.value.id,
      edits: proposal.edits,
    });
    if (dirty.value) {
      saveError.value = "修复期间出现新修改，请核对后再载入。";
      return;
    }
    const activePath = activeFilePath.value || project.value.mainFile;
    const payload = await invoke<LatexProject>("open_latex_project", {
      projectId: project.value.id,
    });
    if (dirty.value) {
      saveError.value = "修复期间出现新修改，请核对后再载入。";
      return;
    }
    project.value = payload;
    previewPath.value = payload.pdfPath;
    updateProjectSummary(payload);
    activeAssetPath.value = "";
    activeFilePath.value = "";
    editorContent.value = "";
    savedContent.value = "";
    const nextPath = treeContains(payload.files, activePath)
      ? activePath
      : payload.mainFile;
    await openFile(nextPath);
    await refreshCompletionContext();
    closeCompileFix();
    compileFixLoading.value = false;
    setStatus("Agent 修改已应用，正在重新编译", "working");
    await compileProject(lastCompileEntry.value || undefined);
  } catch (error) {
    compileFixError.value = errorMessage(error);
    setStatus(compileFixError.value, "error");
  } finally {
    compileFixLoading.value = false;
  }
}

async function handleEditorFileDrop(payload: {
  files: File[];
  range: LatexTextRange;
}) {
  if (!project.value || building.value || imageActionBusy.value) {
    return;
  }
  externalDropActive.value = false;
  if (!payload.files.length) {
    return;
  }
  imageActionBusy.value = true;
  try {
    const insertPaths: string[] = [];
    const importedPaths: string[] = [];
    let reused = 0;
    for (const file of payload.files) {
      const insertExtension = imageExtensionFromFileName(file.name);
      if (insertExtension) {
        const stored = await storeBrowserFile(
          file,
          insertExtension,
          "dropped",
          "figures",
        );
        insertPaths.push(stored.path);
        importedPaths.push(stored.path);
        if (stored.reused) {
          reused += 1;
        }
        continue;
      }
      const assetExtension = assetExtensionFromFileName(file.name);
      if (assetExtension) {
        const stored = await storeBrowserFile(
          file,
          assetExtension,
          "dropped",
          "figures",
        );
        importedPaths.push(stored.path);
        if (stored.reused) {
          reused += 1;
        }
      } else {
        importedPaths.push(await storeArbitraryFile(file, ""));
      }
    }
    await reloadProjectAfterImageMutation();
    if (insertPaths.length) {
      await insertImportedImages(insertPaths, payload.range);
    } else if (importedPaths[0] && isAssetFile(importedPaths[0])) {
      await openAsset(importedPaths[0]);
    }
    const importedCount = new Set(importedPaths).size;
    setStatus(
      insertPaths.length
        ? `已插入 ${new Set(insertPaths).size} 张图片，并导入 ${importedCount} 个文件`
        : reused > 0
          ? `已导入 ${importedCount} 个文件，复用 ${reused} 个重复资源`
          : `已导入 ${importedCount} 个文件`,
      "success",
    );
  } catch (error) {
    setStatus(errorMessage(error), "error");
  } finally {
    imageActionBusy.value = false;
  }
}

async function handleEditorAssetDrop(payload: {
  paths: string[];
  range: LatexTextRange;
}) {
  if (imageActionBusy.value || building.value) {
    return;
  }
  if (!payload.paths.some(isInsertableImagePath)) {
    setStatus("EPS 文件暂时不能直接插入，请转换为 PDF 或 PNG", "error");
    return;
  }
  imageActionBusy.value = true;
  try {
    await insertImportedImages(payload.paths, payload.range);
  } finally {
    imageActionBusy.value = false;
  }
}

function editorDropAccepts(event: DragEvent): boolean {
  const types = Array.from(event.dataTransfer?.types ?? []);
  return (
    types.includes("sci-assets") ||
    types.includes("Files") ||
    types.includes("application/x-scibento-latex-asset-paths") ||
    getDraggingAssetPaths().length > 0
  );
}

function handleEditorDragOver(event: DragEvent) {
  if (!editorDropAccepts(event)) {
    return;
  }
  event.preventDefault();
  event.stopPropagation();
  if (event.dataTransfer) {
    event.dataTransfer.dropEffect = "copy";
  }
  externalDropActive.value = true;
}

function handleEditorDragLeave(event: DragEvent) {
  const current = event.currentTarget as HTMLElement | null;
  const related = event.relatedTarget as Node | null;
  if (current && related && current.contains(related)) {
    return;
  }
  externalDropActive.value = false;
}

async function dropResources(ids: string[], range: LatexTextRange) {
  try {
    const { assets, readBytes } = await import("@/composables/useResearch");
    const files = await Promise.all(
      assets.value
        .filter((a) => ids.includes(a.id))
        .map(async (a) => new File([await readBytes(a)], a.name)),
    );
    await handleEditorFileDrop({ files, range });
  } catch (e) {
    setStatus(errorMessage(e), "error");
  }
}
function handleEditorDrop(event: DragEvent) {
  if (!editorDropAccepts(event)) {
    return;
  }
  event.preventDefault();
  event.stopPropagation();
  externalDropActive.value = false;
  const range = editorRef.value?.getPositionAtPoint(
    event.clientX,
    event.clientY,
  ) ?? { from: 0, to: 0 };
  const ids = event.dataTransfer?.getData("sci-assets");
  if (ids) {
    void dropResources(ids.split(","), range);
    return;
  }
  const raw = event.dataTransfer?.getData(
    "application/x-scibento-latex-asset-paths",
  );
  if (raw) {
    try {
      const parsed = JSON.parse(raw);
      if (Array.isArray(parsed)) {
        const paths = parsed.filter(
          (value): value is string => typeof value === "string",
        );
        if (paths.length) {
          clearDraggingAssetPaths();
          void handleEditorAssetDrop({ paths, range });
          return;
        }
      }
    } catch {
      // File drops are handled below if custom tree metadata is malformed.
    }
  }
  const sharedAssetPaths = getDraggingAssetPaths();
  const types = Array.from(event.dataTransfer?.types ?? []);
  if (sharedAssetPaths.length && !types.includes("Files")) {
    clearDraggingAssetPaths();
    void handleEditorAssetDrop({ paths: sharedAssetPaths, range });
    return;
  }
  const files = Array.from(event.dataTransfer?.files ?? []);
  if (files.length) {
    void handleEditorFileDrop({ files, range });
  }
}

async function compileProject(entryOverride?: string) {
  if (building.value || compileFixLoading.value || !project.value) {
    return;
  }
  if (compileFixOpen.value) {
    closeCompileFix();
  }
  const saved = await saveCurrent();
  if (!saved) {
    diagnosticsOpen.value = true;
    diagnosticTab.value = "log";
    return;
  }
  diagnosticsOpen.value = false;
  building.value = true;
  const compileEntry =
    entryOverride && treeContains(project.value.files, entryOverride)
      ? entryOverride
      : project.value.mainFile;
  lastCompileEntry.value = compileEntry;
  diagnostics.value = [];
  buildLog.value = [];
  diagnosticTab.value = "problems";
  setStatus("正在编译", "working");
  try {
    const result = await invoke<LatexBuildResult>("compile_latex_project", {
      request: {
        projectId: project.value.id,
        mainFile: compileEntry,
        offline: offline.value,
      },
    });
    buildLog.value = result.log;
    diagnostics.value = result.diagnostics;
    if (result.cancelled) {
      setStatus("编译已停止", "idle");
      return;
    }
    if (result.success) {
      if (result.pdfPath) {
        previewPath.value = result.pdfPath;
        previewRevision.value += 1;
      }
      const seconds = (result.durationMs / 1000).toFixed(1);
      setStatus(
        result.diagnostics.length
          ? `编译完成 · ${seconds}s · ${result.diagnostics.length} 条提示`
          : `编译完成 · ${seconds}s`,
        "success",
      );
      if (project.value) {
        project.value = {
          ...project.value,
          pdfPath: result.pdfPath,
          lastCompiledAt: Date.now(),
        };
      }
      if (!hiddenPaneIds.value.includes("preview"))
        windowWorkspace.value?.activate("preview");
    } else {
      const count = result.diagnostics.filter(
        (item) => item.severity === "error",
      ).length;
      setStatus(count ? `编译失败 · ${count} 个错误` : "编译失败", "error");
      diagnosticsOpen.value = true;
      diagnosticTab.value = result.diagnostics.length ? "problems" : "log";
    }
  } catch (error) {
    const message = errorMessage(error);
    buildLog.value = [...buildLog.value, message];
    setStatus(message, "error");
    diagnosticsOpen.value = true;
    diagnosticTab.value = "log";
  } finally {
    building.value = false;
  }
}

async function cancelBuild() {
  if (!project.value || !building.value) {
    return;
  }
  setStatus("正在停止编译", "working");
  try {
    await invoke("cancel_latex_build", {
      projectId: project.value.id,
    });
  } catch (error) {
    setStatus(errorMessage(error), "error");
  }
}

async function forwardSync(lineOverride?: number) {
  if (
    !project.value ||
    !activeFilePath.value ||
    !previewPath.value ||
    building.value
  ) {
    setStatus("请先完成一次编译，再同步到 PDF", "error");
    return;
  }
  try {
    const line = lineOverride ?? editorRef.value?.getCursorLine() ?? 1;
    const target = await invoke<LatexForwardSync>("forward_sync_latex", {
      projectId: project.value.id,
      path: activeFilePath.value,
      line,
    });
    await openPane("preview");
    await nextTick();
    const moved = await previewRef.value?.jumpToSyncLocation(
      target.page,
      target.x,
      target.y,
    );
    setStatus(
      moved
        ? `已定位到第 ${target.page} 页 · 源码第 ${line} 行`
        : "PDF 预览尚未准备好",
      moved ? "success" : "error",
    );
  } catch (error) {
    setStatus(errorMessage(error), "error");
  }
}

async function beforePreviewEdit(path: string): Promise<boolean> {
  if (activeFilePath.value === path) {
    return saveCurrent();
  }
  return true;
}

async function locateSourceFromPreview(location: LatexReverseSync) {
  if (!project.value) {
    return;
  }
  activeAssetPath.value = "";
  if (activeFilePath.value !== location.path) {
    await openFile(location.path);
  }
  if (activeFilePath.value !== location.path) {
    return;
  }
  windowWorkspace.value?.activate("editor");
  await nextTick();
  editorRef.value?.goToLine(location.line);
  setStatus(`已定位到 ${location.path} · 第 ${location.line} 行`, "success");
}

async function applyPreviewEdit(proposal: LatexEditProposal) {
  if (building.value || !project.value) {
    return;
  }
  activeAssetPath.value = "";
  if (activeFilePath.value !== proposal.path) {
    await openFile(proposal.path);
  }
  if (activeFilePath.value !== proposal.path) {
    setStatus("无法打开待修改的源码文件", "error");
    return;
  }
  await nextTick();
  const replaced =
    editorRef.value?.replaceLineRange(
      proposal.startLine,
      proposal.endLine,
      proposal.original,
      proposal.replacement,
    ) ?? false;
  if (!replaced) {
    setStatus("源码在生成修改后发生了变化，请重新划词生成", "error");
    return;
  }
  const saved = await saveCurrent();
  if (saved) {
    await refreshCompletionContext();
    setStatus("修改已应用，重新编译后可在 PDF 中查看", "success");
  }
}

function handlePreviewSyncError(message: string) {
  setStatus(message, "error");
}

function toggleOffline() {
  offline.value = !offline.value;
  window.localStorage.setItem("scibento.latexOffline", String(offline.value));
  setStatus(
    offline.value ? "已切换为离线编译" : "已切换为在线获取缺失宏包",
    "idle",
  );
}

function toggleDiagnostics(tab?: "problems" | "log") {
  if (tab) {
    if (diagnosticsOpen.value && diagnosticTab.value === tab) {
      diagnosticsOpen.value = false;
    } else {
      diagnosticsOpen.value = true;
      diagnosticTab.value = tab;
    }
  } else {
    diagnosticsOpen.value = !diagnosticsOpen.value;
  }
}

function normalizeDiagnosticPath(file: string): string {
  let normalized = file.replace(/\\/g, "/").replace(/^\.\//, "");
  if (project.value) {
    const marker = `/${project.value.id}/`;
    const index = normalized.lastIndexOf(marker);
    if (index >= 0) {
      normalized = normalized.slice(index + marker.length);
    } else if (normalized.startsWith(`${project.value.id}/`)) {
      normalized = normalized.slice(project.value.id.length + 1);
    }
  }
  return normalized;
}

async function openDiagnostic(diagnostic: LatexDiagnostic) {
  if (!diagnostic.file || !project.value) {
    return;
  }
  const path = normalizeDiagnosticPath(diagnostic.file);
  if (!treeContains(project.value.files, path)) {
    diagnosticTab.value = "log";
    return;
  }
  await openFile(path);
  if (diagnostic.line) {
    await nextTick();
    editorRef.value?.goToLine(diagnostic.line);
  }
}

function handleWindowKeydown(event: KeyboardEvent) {
  if (
    !props.active ||
    event.defaultPrevented ||
    (event.target as Element)?.closest?.(".agent-area")
  )
    return;
  if (event.key === "Escape" && tools.value) tools.value.open = false;
  if (homeVisible.value) {
    return;
  }
  const shortcut = event.ctrlKey || event.metaKey;
  const key = event.key.toLowerCase();
  if (shortcut && key === "s") {
    event.preventDefault();
    void saveCurrent();
  } else if (shortcut && key === "enter") {
    event.preventDefault();
    void compileProject();
  } else if (shortcut && event.shiftKey && key === "l") {
    event.preventDefault();
    void forwardSync();
  }
}

watch(hiddenPaneIds, (value) => {
  if (project.value)
    localStorage.setItem(
      "latex.preview." + project.value.id,
      String(!value.includes("preview")),
    );
});
watch(editorContent, () => {
  if (
    editorLoading.value ||
    !activeFilePath.value ||
    editorContent.value === savedContent.value
  ) {
    return;
  }
  scheduleSave();
});

onMounted(() => {
  window.addEventListener("keydown", handleWindowKeydown);
  if ("__TAURI_INTERNALS__" in window) {
    void listen<LatexBuildProgressPayload>("latex:build_progress", (event) => {
      if (!building.value || event.payload.projectId !== project.value?.id) {
        return;
      }
      buildLog.value.push(event.payload.line);
      if (buildLog.value.length > 2500) {
        buildLog.value.splice(0, buildLog.value.length - 2500);
      }
      const lastLine = event.payload.line;
      if (lastLine) {
        setStatus(`正在编译 · ${lastLine.slice(0, 70)}`, "working");
      }
    }).then((unlisten) => {
      unlistenBuild = unlisten;
    });
    void listen<DeltaPayload>("turn:delta", (event) => {
      handleChatDelta(event.payload);
    }).then((unlisten) => {
      unlistenDelta = unlisten;
    });
    void listen<ProgressPayload>("turn:progress", (event) => {
      handleChatProgress(event.payload);
    }).then((unlisten) => {
      unlistenProgress = unlisten;
    });
  }
  if (homeVisible.value && !props.documentPending) void bootstrap();
});

onBeforeUnmount(() => {
  window.removeEventListener("keydown", handleWindowKeydown);
  if (saveTimer) {
    window.clearTimeout(saveTimer);
  }
  unlistenBuild?.();
  unlistenDelta?.();
  unlistenProgress?.();
  externalDropActive.value = false;
  if (building.value && project.value) {
    void invoke("cancel_latex_build", { projectId: project.value.id });
  }
});
onMounted(() => document.addEventListener("pointerdown", dismissTools));
onBeforeUnmount(() =>
  document.removeEventListener("pointerdown", dismissTools),
);
const versionsOpen = ref(false);
const citation = ref<Asset>();
const citationKey = ref("");
const citationTitle = ref("");
const citationBusy = ref(false);
const texPath = computed(() => /\.tex$/i.test(activeFilePath.value));
const currentLine = ref(1);
watch(activeFilePath, () => (currentLine.value = 1));
const wordCount = computed(
  () =>
    (
      editorContent.value
        .replace(/\\\w+|%[^\n]*/g, "")
        .match(/[\u3400-\u9fff]|\w+/g) || []
    ).length,
);
function texLiteral(value: string) {
  return value.replace(/[\\{}#$%&_~^]/g, (c) =>
    c === "\\"
      ? "\\textbackslash{}"
      : c === "~"
        ? "\\textasciitilde{}"
        : c === "^"
          ? "\\textasciicircum{}"
          : "\\" + c,
  );
}
async function navigateHeading(row: Heading) {
  await openFile(row.path);
  if (activeFilePath.value !== row.path) return;
  await openPane("editor");
  editorRef.value?.goToLine(row.line);
}
async function showHistory() {
  if (!project.value || !(await saveCurrent())) return;
  if (!activeFilePath.value) {
    reviewOpen.value = true;
    return;
  }
  versionsOpen.value = true;
}
async function restoreSource(value: string) {
  if (!project.value) return false;
  try {
    await invoke("write_latex_file", {
      projectId: project.value.id,
      path: activeFilePath.value,
      content: value,
      expectedContent: savedContent.value,
    });
    savedContent.value = editorContent.value = value;
    setStatus("已恢复版本", "success");
    void refreshCompletionContext();
    return true;
  } catch (e) {
    saveError.value = errorMessage(e);
    return false;
  }
}
async function toggleTools() {
  await openPane("editor");
  if (tools.value) tools.value.open = !tools.value.open;
}
async function prepareInsert() {
  if (!texPath.value || !project.value || editorLoading.value) {
    report("请先选择 .tex 文件");
    return false;
  }
  activeAssetPath.value = "";
  await openPane("editor");
  return !!editorRef.value;
}
async function cite(key: string) {
  if (await prepareInsert())
    editorRef.value?.insertInline("\\cite{" + key + "}");
}
async function newSection(name: string) {
  if (!(await prepareInsert())) return;
  const end = editorContent.value.indexOf("\\end{document}");
  const range = end < 0 ? undefined : { from: end, to: end };
  editorRef.value?.insertBlock("\\section{" + texLiteral(name) + "}", range);
}
async function addImage(path: string) {
  if (await prepareInsert()) await insertImportedImages([path]);
}
async function insertMaterial(asset: Asset) {
  if (!(await prepareInsert())) return;
  if (asset.kind === "文献") {
    citationKey.value = "";
    citationTitle.value = asset.name.replace(/\.pdf$/i, "");
    citation.value = asset;
  } else if (isInsertableImagePath(asset.path)) {
    await importImagesAndInsert([asset.path]);
  } else {
    try {
      const path = await storeArbitraryFile(
        new File(
          [await readBytes(asset)],
          asset.path.split(/[/\\]/).pop() || asset.name,
        ),
        "",
      );
      await reloadProjectAfterImageMutation();
      setStatus("已复制到 " + path, "success");
    } catch (e) {
      report(errorMessage(e));
    }
  }
}
async function confirmCitation() {
  const p = project.value,
    key = citationKey.value.trim();
  if (!p || !key || citationBusy.value) return;
  if (!/^[A-Za-z0-9:_.-]+$/.test(key))
    return report("引用键仅支持字母、数字和 : _ . -");
  citationBusy.value = true;
  try {
    if (!completionContext.value.citations.includes(key)) {
      if (!treeContains(p.files, "references.bib"))
        throw new Error(
          "该工程没有 references.bib，请先在工程中添加参考文献条目",
        );
      const args = { projectId: p.id, path: "references.bib" };
      const before = await invoke<string>("read_latex_file", args);
      const keys = Array.from(
        before.matchAll(/@\w+\s*[{(]\s*([^,\s]+)/g),
        (m) => m[1],
      );
      if (!keys.includes(key)) {
        if (!citationTitle.value.trim()) throw new Error("请填写文献标题");
        const content =
          before +
          "\n@misc{" +
          key +
          ",\n  title = {" +
          texLiteral(citationTitle.value.trim()) +
          "}\n}\n";
        await invoke("write_latex_file", {
          ...args,
          content,
          expectedContent: before,
        });
      }
      await refreshCompletionContext();
    }
    citation.value = undefined;
    await nextTick();
    await cite(key);
  } catch (e) {
    report(errorMessage(e));
  } finally {
    citationBusy.value = false;
  }
}
watch(
  () => [
    insertion.value,
    props.active,
    project.value?.id,
    editorLoading.value,
    activeFilePath.value,
    editorRef.value,
  ],
  () => {
    const target = insertion.value;
    if (
      target &&
      props.active &&
      target.id === project.value?.id &&
      !editorLoading.value &&
      editorRef.value &&
      activeFilePath.value
    ) {
      insertion.value = undefined;
      void insertMaterial(target.asset);
    }
  },
  { flush: "post" },
);
function selectionText() {
  return editorRef.value?.selectText() || "";
}
defineExpose({
  showHistory,
  toggleTools,
  selectionText,
  openFile,
  dirty,
  building,
  saving,
  chatRunning,
  openProject,
  loadFromHome,
  openProjectFolder,
  project,
  homeVisible,
  activeFilePath,
  saveCurrent,
});
</script>

<template>
  <div class="latex-workspace">
    <div
      v-if="homeVisible && documentPending"
      role="status"
      style="margin: auto; color: var(--text)"
    >
      {{ homeError || "正在打开论文…" }}
    </div>
    <LatexProjectHome
      v-else-if="homeVisible"
      :projects="projects"
      :loading="homeLoading"
      :busy="homeBusy"
      :error="homeError"
      @open="openProjectFromHome"
      @open-folder="openProjectFolder"
      @reveal-folder="revealProjectFolder"
      @create="createProject"
      @import-archive="importProjectArchive"
    />
    <template v-else>
      <WritingRail
        :line="currentLine"
        v-if="project"
        :project="project"
        :active="!!active"
        :compact="!!compact"
        :path="activeFilePath"
        :text="editorContent"
        :completion="completionContext"
        @navigate="navigateHeading"
        @settings="emitWorkspace('settings')"
        @open="emitWorkspace('open-asset', $event)"
        @attach="emitWorkspace('attach', $event)"
        @insert="insertMaterial"
        @image="addImage"
        @cite="cite"
        @section="newSection"
      >
        <LatexFileTree
          :project-id="project.id"
          :nodes="project.files"
          :selected-path="selectedTreePath"
          :main-file="project.mainFile"
          :before-change="saveCurrent"
          @open="handleTreeOpen"
          @changed="handleTreeChanged"
          @error="handleTreeError"
          @drop-files="handleTreeFileDrop"
        />
      </WritingRail>
      <PaperChanges
        v-if="reviewOpen && project"
        :project-id="project.id"
        :save="saveCurrent"
        @updated="reviewSaved"
        @close="reviewOpen = false"
      />
      <ChapterHistory
        v-if="versionsOpen && project"
        :project-id="project.id"
        :path="activeFilePath"
        :text="editorContent"
        :restore="restoreSource"
        @reviews="
          versionsOpen = false;
          reviewOpen = true;
        "
        @close="versionsOpen = false"
      />
      <dialog
        v-if="citation"
        v-modal
        class="choose-entry"
        @cancel="citation = undefined"
      >
        <form @submit.prevent="confirmCitation">
          <h2>插入引用</h2>
          <input
            required
            v-model.trim="citationKey"
            list="bib-keys"
            placeholder="BibTeX 引用键"
            autofocus
          />
          <datalist id="bib-keys">
            <option v-for="k in completionContext.citations" :key="k">
              {{ k }}
            </option>
          </datalist>
          <template v-if="!completionContext.citations.includes(citationKey)"
            ><input
              v-model="citationTitle"
              aria-label="文献标题"
              required
            /><small>新条目将以标题写入 references.bib</small></template
          >
          <button type="submit" :disabled="citationBusy">插入引用</button
          ><button type="button" @click="citation = undefined">取消</button>
        </form>
      </dialog>
      <WindowWorkspace
        ref="windowWorkspace"
        :windows="latexWindows"
        :hidden-ids="
          compact
            ? [...hiddenPaneIds.filter((id) => id !== 'editor'), 'chat']
            : hiddenPaneIds
        "
        @update:hidden-ids="hiddenPaneIds = $event"
        :key="project?.id"
        :storage-key="'scibento.latexWindowLayout.' + project?.id"
        default-active="editor"
        :compact-breakpoint="718"
      >
        <template #editor>
          <section
            @contextmenu="lineMenu"
            class="latex-editor-window"
            aria-label="LaTeX 编辑器"
          >
            <header class="latex-toolbar">
              <FileCode2 :size="16" style="color: var(--focus)" />
              <button
                class="review-link"
                v-if="pendingReviews"
                @click="reviewOpen = true"
              >
                审阅修改 · {{ pendingReviews }}
              </button>
              <strong class="chapter" :title="selectedTreePath">{{
                selectedTreePath.split("/").pop()
              }}</strong>
              <div class="toolbar-spacer" />
              <button
                class="latex-icon-button"
                title="同步到 PDF"
                :disabled="!previewPath || building"
                @click="forwardSync()"
              >
                <ScanText :size="16" />
              </button>
              <button
                v-if="!hiddenPaneIds.includes('preview')"
                class="latex-icon-button"
                title="收起 PDF"
                @click="closePane('preview')"
              >
                <PanelRight :size="16" />
              </button>
              <button
                v-if="errorCount + warningCount"
                class="latex-icon-button"
                title="编译诊断"
                @click="toggleDiagnostics()"
              >
                <ListChecks :size="16" />{{ errorCount + warningCount }}
              </button>
              <button
                v-if="hiddenPaneIds.includes('preview')"
                title="显示 PDF"
                class="latex-icon-button"
                @click="openPane('preview')"
              >
                <PanelRight :size="16" />
              </button>
              <Button
                size="sm"
                type="button"
                class="latex-compile-button"
                :class="{
                  dangerous: building,
                  fallback: !hiddenPaneIds.includes('preview'),
                }"
                :title="
                  building ? '停止编译' : `编译 (${shortcutModifier}+Enter)`
                "
                @click="building ? cancelBuild() : compileProject()"
              >
                <Square
                  v-if="building"
                  :size="13"
                  fill="currentColor"
                  aria-hidden="true"
                />
                <Play
                  v-else
                  :size="14"
                  fill="currentColor"
                  aria-hidden="true"
                />
                <span>{{ building ? "停止" : "编译" }}</span>
              </Button>

              <details ref="tools" class="paper-tools">
                <summary class="latex-icon-button" title="编辑工具">
                  <Ellipsis :size="17" />
                </summary>
                <div
                  @click="
                    ($event.target as Element).closest('button') &&
                    tools &&
                    (tools.open = false)
                  "
                >
                  <label v-if="project"
                    >主文件<select
                      aria-label="主文件"
                      :value="project.mainFile"
                      @change="selectMain"
                    >
                      <option
                        v-for="file in texFiles(project.files)"
                        :key="file"
                      >
                        {{ file }}
                      </option>
                    </select></label
                  >
                  <button
                    :disabled="building || imageActionBusy"
                    @click="chooseImageToInsert"
                  >
                    插入图片
                  </button>
                  <button @click="toggleDiagnostics()">编译诊断与日志</button>
                  <button :aria-pressed="offline" @click="toggleOffline()">
                    {{ offline ? "✓ " : "" }}仅使用离线宏包
                  </button>
                  <button :disabled="building" @click="exportProject()">
                    导出项目压缩包
                  </button>

                  <button
                    @click="reloadFromDisk"
                    :disabled="saving || !activeFilePath"
                  >
                    重新载入文件
                  </button>
                </div>
              </details>
            </header>

            <div
              v-if="externalDropActive"
              class="external-drop-overlay"
              role="status"
              aria-live="polite"
            >
              <ImagePlus :size="25" aria-hidden="true" />
              <span>释放以插入图片</span>
            </div>

            <div class="save-error" v-if="recovery !== undefined">
              发现未保存的草稿<button @click="recoverDraft(true)">
                恢复到编辑器</button
              ><button @click="recoverDraft(false)">保留磁盘内容</button>
            </div>
            <div v-if="saveError" role="alert" class="save-error">
              {{ saveError }} <button @click="reloadFromDisk">重新载入</button>
            </div>
            <div class="latex-editor-body single">
              <div
                class="code-area"
                @dragenter.capture="handleEditorDragOver"
                @dragover.capture="handleEditorDragOver"
                @dragleave.capture="handleEditorDragLeave"
                @drop.capture="handleEditorDrop"
              >
                <div v-if="editorLoading" class="editor-state">
                  <LoaderCircle :size="22" class="spin" aria-hidden="true" />
                  正在读取文件
                </div>
                <div
                  v-else-if="!activeFilePath && !activeAssetPath"
                  class="editor-state"
                >
                  从左侧文件树选择一个文件开始编辑
                </div>
                <LatexEditor
                  @line="currentLine = $event"
                  v-else-if="activeFilePath"
                  v-show="!activeAssetPath"
                  ref="editorRef"
                  :model-value="editorContent"
                  @update:model-value="editSource"
                  :key="String(recovery !== undefined)"
                  :readonly="recovery !== undefined"
                  :file-path="activeFilePath"
                  :project-key="project?.id"
                  :completion-context="completionContext"
                  @paste-image="handleEditorImagePaste"
                  @drop-assets="handleEditorAssetDrop"
                  @drop-files="handleEditorFileDrop"
                  @drop-hover="externalDropActive = $event"
                  @sync-line="forwardSync"
                />
                <LatexAssetPreview
                  v-if="activeAssetPath && project"
                  :key="`${project.id}:${activeAssetPath}`"
                  :project-id="project.id"
                  :path="activeAssetPath"
                  @insert-image="insertImageFromPreview"
                />
              </div>
            </div>

            <section
              v-if="diagnosticsOpen"
              class="diagnostics-panel"
              :class="{ 'fix-open': compileFixOpen }"
              aria-label="编译诊断"
            >
              <header class="diagnostics-header">
                <div
                  class="diagnostic-tabs"
                  role="tablist"
                  aria-label="诊断视图"
                >
                  <button
                    type="button"
                    role="tab"
                    :aria-selected="diagnosticTab === 'problems'"
                    :class="{ active: diagnosticTab === 'problems' }"
                    @click="diagnosticTab = 'problems'"
                  >
                    <ListChecks :size="14" aria-hidden="true" />
                    问题
                    <span v-if="diagnostics.length">{{
                      diagnostics.length
                    }}</span>
                  </button>
                  <button
                    type="button"
                    role="tab"
                    :aria-selected="diagnosticTab === 'log'"
                    :class="{ active: diagnosticTab === 'log' }"
                    @click="diagnosticTab = 'log'"
                  >
                    <ScrollText :size="14" aria-hidden="true" />
                    原始日志
                  </button>
                </div>
                <div class="diagnostics-actions">
                  <button
                    v-if="canRequestCompileFix || compileFixOpen"
                    type="button"
                    class="compile-fix-trigger"
                    :disabled="building || compileFixLoading"
                    @click="requestCompileFix"
                  >
                    <LoaderCircle
                      v-if="compileFixLoading && !compileFixProposal"
                      :size="13"
                      class="spin"
                      aria-hidden="true"
                    />
                    <Sparkles v-else :size="13" aria-hidden="true" />
                    Agent 修复
                  </button>
                  <button
                    type="button"
                    class="panel-close"
                    aria-label="关闭诊断"
                    title="关闭"
                    @click="
                      diagnosticsOpen = false;
                      closeCompileFix();
                    "
                  >
                    <X :size="14" />
                  </button>
                </div>
              </header>

              <section
                v-if="compileFixOpen"
                class="compile-fix-panel"
                aria-label="Agent 编译修复"
              >
                <div
                  v-if="compileFixLoading && !compileFixProposal"
                  class="compile-fix-state"
                >
                  <LoaderCircle :size="16" class="spin" aria-hidden="true" />
                  正在分析编译错误和项目源码
                </div>
                <p
                  v-else-if="compileFixError"
                  class="compile-fix-error"
                  role="alert"
                >
                  <CircleAlert :size="15" aria-hidden="true" />
                  <span>{{ compileFixError }}</span>
                </p>
                <template v-else-if="compileFixProposal">
                  <header class="compile-fix-summary">
                    <Sparkles :size="14" aria-hidden="true" />
                    <span>{{ compileFixProposal.summary }}</span>
                  </header>
                  <div class="compile-fix-edits">
                    <article
                      v-for="(edit, index) in compileFixProposal.edits"
                      :key="`${edit.path}-${edit.startLine}-${index}`"
                    >
                      <header>
                        <code>{{ edit.path }}</code>
                        <span>
                          第 {{ edit.startLine
                          }}<template v-if="edit.endLine > edit.startLine">
                            -{{ edit.endLine }}</template
                          >
                          行
                        </span>
                      </header>
                      <textarea
                        v-model="edit.replacement"
                        rows="4"
                        spellcheck="false"
                        :aria-label="`${edit.path} 修改内容`"
                      ></textarea>
                    </article>
                  </div>
                  <footer class="compile-fix-actions">
                    <button
                      type="button"
                      :disabled="compileFixLoading"
                      @click="closeCompileFix"
                    >
                      放弃
                    </button>
                    <button
                      type="button"
                      class="primary"
                      :disabled="compileFixLoading"
                      @click="applyCompileFix"
                    >
                      <LoaderCircle
                        v-if="compileFixLoading"
                        :size="14"
                        class="spin"
                        aria-hidden="true"
                      />
                      <Check v-else :size="14" aria-hidden="true" />
                      应用并重新编译
                    </button>
                  </footer>
                </template>
              </section>

              <div v-if="diagnosticTab === 'problems'" class="diagnostics-list">
                <button
                  v-for="(item, index) in diagnostics"
                  :key="`${item.severity}-${item.file}-${item.line}-${index}`"
                  type="button"
                  class="diagnostic-row"
                  :class="item.severity"
                  :title="`${item.file ?? item.severity}${item.line ? `:${item.line}` : ''} ${item.message}`"
                  @click="openDiagnostic(item)"
                >
                  <CircleAlert
                    v-if="item.severity === 'error'"
                    :size="14"
                    aria-hidden="true"
                  />
                  <TriangleAlert v-else :size="14" aria-hidden="true" />
                  <span class="diagnostic-location">
                    {{
                      item.file
                        ? `${item.file}${item.line ? `:${item.line}` : ""}`
                        : item.severity
                    }}
                  </span>
                  <span class="diagnostic-message">{{ item.message }}</span>
                </button>
                <p v-if="!diagnostics.length" class="diagnostics-empty">
                  暂无错误或警告
                </p>
              </div>

              <pre v-else class="build-log">{{
                buildLog.length ? buildLog.join("\n") : "暂无编译日志"
              }}</pre>
            </section>

            <footer class="latex-statusbar">
              <span class="active-path" :title="project?.mainFile">
                主文件　{{ project?.mainFile }}
              </span>
              <span>{{ wordCount }} 字</span
              ><span
                v-if="activeFilePath"
                class="save-state"
                :class="{ dirty }"
              >
                {{ saving ? "保存中…" : dirty ? "未保存" : "已保存" }}
              </span>
              <span class="toolbar-spacer"></span>
              <span
                class="build-status"
                :title="statusMessage"
                :class="statusKind"
                >{{ statusMessage }}</span
              >
            </footer>
          </section>
        </template>

        <template #preview>
          <LatexPreviewPane
            ref="previewRef"
            :project-id="project?.id ?? null"
            :has-preview="Boolean(previewPath)"
            :revision="previewRevision"
            :building="building"
            :permission-mode="permissionMode"
            :before-edit="beforePreviewEdit"
            @locate-source="locateSourceFromPreview"
            @apply-edit="applyPreviewEdit"
            @sync-error="handlePreviewSyncError"
            @close="closePane('preview')"
          >
            <template #drag-handle>
              <Button
                size="sm"
                type="button"
                class="latex-compile-button"
                :class="{ dangerous: building }"
                :title="
                  building ? '停止编译' : `编译 (${shortcutModifier}+Enter)`
                "
                @click="building ? cancelBuild() : compileProject()"
              >
                <Square
                  v-if="building"
                  :size="13"
                  fill="currentColor"
                  aria-hidden="true"
                />
                <Play
                  v-else
                  :size="14"
                  fill="currentColor"
                  aria-hidden="true"
                />
                <span>{{ building ? "停止" : "编译" }}</span>
              </Button>
              <button
                v-if="previewPath"
                class="pdf-save"
                :disabled="!pdfCurrent || building || pdfBusy"
                :title="pdfCurrent ? '导出 PDF' : '上次编译结果，请重新编译'"
                @click="exportPdf"
              >
                <Download v-if="pdfCurrent" :size="15" />{{ previewStatus }}
              </button>
            </template>
          </LatexPreviewPane>
        </template>

        <template #chat>
          <LatexChatPane
            ref="chatPane"
            v-model:input="chatInput"
            :project-name="project?.name ?? '论文项目'"
            :messages="chatMessages"
            :running="chatRunning"
            :status-text="chatStatusText"
            @send="sendChat"
            @reset="resetChat"
            @close="closePane('chat')"
          >
            <template #drag-handle>
              <WorkspaceDragHandle
                window-id="chat"
                label="移动论文写作对话窗口"
              />
            </template>
          </LatexChatPane>
        </template>
      </WindowWorkspace>
    </template>
  </div>
</template>

<style scoped>
.latex-workspace {
  display: flex;
  flex-direction: row;
  width: 100%;
  height: 100%;
  min-width: 0;
  min-height: 0;
  overflow: hidden;
  background: var(--bg);
}

.latex-workspace > :deep(.window-workspace) {
  flex: 1 1 0;
  min-width: 0;
  min-height: 0;
}

.latex-editor-window {
  position: relative;
  display: flex;
  flex-direction: column;
  width: 100%;
  height: 100%;
  min-width: 0;
  min-height: 0;
  overflow: hidden;
  background: var(--bg);
  color: var(--text);
  container-type: inline-size;
}

.latex-toolbar {
  position: relative;
  z-index: 12;
  display: flex;
  align-items: center;
  gap: 5px;
  flex: none;
  min-width: 0;
  height: 46px;
  padding: 0 9px 0 7px;
  border-bottom: 1px solid var(--app-border);
  background: var(--surface);
}

.toolbar-spacer {
  flex: 1 1 auto;
  min-width: 12px;
}

.latex-tool-button,
.latex-icon-button {
  flex: none;
  border: 0;
  background: transparent;
  color: var(--text-muted);
  box-shadow: none;
}

.latex-tool-button {
  height: 30px;
  padding: 0 8px;
  border-radius: 7px;
  font-size: 11px;
}

.latex-icon-button {
  position: relative;
  width: 30px;
  height: 30px;
  padding: 0;
  border-radius: 7px;
}

.latex-tool-button:hover:not(:disabled),
.latex-icon-button:hover:not(:disabled),
.latex-icon-button.active {
  background: var(--surface-hover);
  color: var(--text);
}

.latex-tool-button:disabled {
  opacity: 0.35;
}

.latex-compile-button {
  flex: none;
  height: 30px;
  padding: 0 10px;
  border: 1px solid var(--focus);
  border-radius: 7px;
  background: #3d5fc8;
  color: #fff;
  font-size: 11px;
  font-weight: 650;
  box-shadow: none;
}

.latex-compile-button:hover {
  background: #4d6fd9;
}

.latex-compile-button.dangerous {
  border-color: var(--app-border-strong);
  background: #5c3330;
}

.latex-compile-button.dangerous:hover {
  background: #71413d;
}

.diagnostic-count {
  position: absolute;
  top: 0;
  right: 0;
  display: grid;
  min-width: 14px;
  height: 14px;
  padding: 0 3px;
  place-items: center;
  border-radius: 999px;
  background: #a77b3f;
  color: #171717;
  font-size: 8px;
  font-weight: 750;
}

.diagnostic-count.error {
  background: #d35f56;
  color: #fff;
}

.panel-close {
  display: grid;
  width: 26px;
  height: 26px;
  padding: 0;
  place-items: center;
  border: 0;
  border-radius: 6px;
  background: transparent;
  color: var(--text-subtle);
  cursor: pointer;
}

.panel-close:hover {
  background: var(--surface-hover);
  color: var(--text);
}

.latex-editor-body {
  display: grid;
  grid-template-columns: 252px minmax(0, 1fr);
  flex: 1 1 auto;
  min-width: 0;
  min-height: 0;
  overflow: hidden;
}

.code-area {
  position: relative;
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  min-width: 0;
  min-height: 0;
  overflow: hidden;
  background: var(--bg);
}

.code-area > * {
  grid-area: 1 / 1;
  min-width: 0;
  min-height: 0;
}

.editor-state {
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 8px;
  color: var(--text-subtle);
  font-size: 12px;
}

.external-drop-overlay {
  position: absolute;
  z-index: 80;
  inset: 46px 0 0;
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 10px;
  border: 1px solid var(--focus);
  background: rgb(25 29 40 / 88%);
  color: var(--focus);
  font-size: 13px;
  font-weight: 600;
  pointer-events: none;
}

.diagnostics-panel {
  display: flex;
  flex: none;
  flex-direction: column;
  height: 174px;
  min-height: 0;
  border-top: 1px solid var(--app-border-strong);
  background: var(--surface);
}

.diagnostics-panel.fix-open {
  height: min(410px, 58%);
}

.diagnostics-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex: none;
  height: 34px;
  padding: 0 6px 0 8px;
  border-bottom: 1px solid var(--app-border);
}

.diagnostics-actions {
  display: flex;
  align-items: center;
  gap: 4px;
}

.compile-fix-trigger {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  height: 26px;
  padding: 0 8px;
  border: 1px solid var(--focus);
  border-radius: 6px;
  background: var(--tint);
  color: var(--focus);
  cursor: pointer;
  font-size: 10px;
  font-weight: 600;
}

.compile-fix-trigger:hover:not(:disabled) {
  background: var(--tint);
  color: var(--text);
}

.compile-fix-trigger:disabled {
  opacity: 0.45;
  cursor: wait;
}

.compile-fix-panel {
  display: grid;
  gap: 8px;
  flex: 0 1 auto;
  max-height: 275px;
  padding: 10px;
  overflow: auto;
  border-bottom: 1px solid var(--app-border-strong);
  background: var(--bg);
}

.compile-fix-state {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 12px 4px;
  color: var(--focus);
  font-size: 11px;
}

.compile-fix-error {
  display: flex;
  align-items: flex-start;
  gap: 7px;
  margin: 0;
  padding: 8px 9px;
  border: 1px solid var(--app-border-strong);
  border-radius: 7px;
  background: var(--latex-error-bg);
  color: var(--latex-error);
  font-size: 11px;
  line-height: 1.5;
}

.compile-fix-summary {
  display: flex;
  align-items: flex-start;
  gap: 6px;
  color: var(--focus);
  font-size: 11px;
  line-height: 1.5;
}

.compile-fix-summary svg {
  flex: none;
  margin-top: 1px;
}

.compile-fix-edits {
  display: grid;
  gap: 8px;
}

.compile-fix-edits article {
  display: grid;
  gap: 5px;
}

.compile-fix-edits article > header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  color: var(--text-subtle);
  font-size: 10px;
}

.compile-fix-edits code {
  overflow: hidden;
  color: var(--focus);
  font-family: "JetBrains Mono", "Cascadia Code", Consolas, monospace;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.compile-fix-edits textarea {
  width: 100%;
  min-width: 0;
  min-height: 76px;
  padding: 7px 8px;
  resize: vertical;
  border: 1px solid var(--app-border-strong);
  border-radius: 7px;
  outline: 0;
  background: var(--bg);
  color: var(--text);
  font-family: "JetBrains Mono", "Cascadia Code", Consolas, monospace;
  font-size: 11px;
  line-height: 1.5;
}

.compile-fix-edits textarea:focus {
  border-color: var(--focus);
  box-shadow: 0 0 0 2px rgb(84 108 178 / 16%);
}

.compile-fix-actions {
  display: flex;
  justify-content: flex-end;
  gap: 6px;
}

.compile-fix-actions button {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  height: 30px;
  padding: 0 10px;
  border: 1px solid var(--app-border-strong);
  border-radius: 7px;
  background: var(--surface-strong);
  color: var(--text-muted);
  cursor: pointer;
  font-size: 11px;
}

.compile-fix-actions button:hover:not(:disabled) {
  background: var(--surface-hover);
  color: var(--text);
}

.compile-fix-actions button.primary {
  border-color: var(--focus);
  background: var(--brand);
  color: #fff;
}

.compile-fix-actions button:disabled {
  opacity: 0.45;
  cursor: wait;
}

.diagnostic-tabs {
  display: flex;
  align-items: center;
  gap: 2px;
  height: 100%;
}

.diagnostic-tabs button {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  height: 26px;
  padding: 0 8px;
  border: 0;
  border-radius: 6px;
  background: transparent;
  color: var(--text-subtle);
  cursor: pointer;
  font-size: 11px;
}

.diagnostic-tabs button.active {
  background: var(--surface-hover);
  color: var(--text);
}

.diagnostic-tabs button span {
  padding: 1px 4px;
  border-radius: 999px;
  background: var(--surface-hover);
  font-size: 9px;
}

.diagnostics-list,
.build-log {
  flex: 1 1 auto;
  min-height: 0;
  margin: 0;
  overflow: auto;
}

.diagnostics-list {
  padding: 4px;
}

.diagnostic-row {
  display: grid;
  grid-template-columns: 16px minmax(88px, 0.35fr) minmax(0, 1fr);
  align-items: start;
  gap: 7px;
  width: 100%;
  padding: 5px 7px;
  border: 0;
  border-radius: 5px;
  background: transparent;
  color: var(--text-muted);
  cursor: pointer;
  font-size: 11px;
  line-height: 1.45;
  text-align: left;
}

.diagnostic-row:hover {
  background: var(--surface-hover);
}

.diagnostic-row.error {
  color: var(--latex-error);
}

.diagnostic-row.warning {
  color: var(--latex-warning);
}

.diagnostic-location {
  overflow: hidden;
  color: var(--focus);
  font-family: "JetBrains Mono", "Cascadia Code", Consolas, monospace;
  font-size: 10px;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.diagnostic-message {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.diagnostics-empty {
  margin: 22px 0;
  color: var(--text-subtle);
  font-size: 11px;
  text-align: center;
}

.build-log {
  padding: 9px 11px 14px;
  color: var(--focus);
  font-family: "JetBrains Mono", "Cascadia Code", Consolas, monospace;
  font-size: 10px;
  line-height: 1.5;
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  user-select: text;
}

.latex-statusbar {
  display: flex;
  align-items: center;
  gap: 9px;
  flex: none;
  height: 25px;
  padding: 0 9px;
  border-top: 1px solid var(--app-border);
  background: var(--surface);
  color: var(--text-subtle);
  font-size: 10px;
}

.active-path {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.save-state {
  flex: none;
  color: var(--latex-success);
}

.save-state.dirty {
  color: var(--latex-warning);
}

.build-status {
  flex: 1 1 auto;
  overflow: hidden;
  text-align: right;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.build-status.success {
  color: var(--latex-success);
}

.build-status.error {
  color: var(--latex-error);
}

.build-status.working {
  color: var(--focus);
}

.spin {
  animation: spin 0.9s linear infinite;
}

@keyframes spin {
  to {
    transform: rotate(360deg);
  }
}

@container (max-width: 590px) {
  .latex-editor-body {
    grid-template-columns: 222px minmax(0, 1fr);
  }
}

@container (max-width: 460px) {
  .latex-editor-body {
    grid-template-columns: 194px minmax(0, 1fr);
  }
}

@media (prefers-reduced-motion: reduce) {
  .spin {
    animation-duration: 0.01ms !important;
  }
}
.latex-editor-body.single {
  grid-template-columns: minmax(0, 1fr);
}
.chapter {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-size: 13px;
  font-weight: 500;
}
.paper-tools summary {
  display: none !important;
}
.latex-toolbar .latex-icon-button:hover {
  color: var(--focus);
}
.latex-compile-button:not(.dangerous) {
  background: var(--brand);
}
.paper-tools summary {
  list-style: none;
  cursor: pointer;
}
.paper-tools summary::-webkit-details-marker {
  display: none;
}
.paper-tools > div {
  position: absolute;
  top: 40px;
  right: 6px;
  max-height: 55vh;
  overflow: auto;
  width: min(235px, 95%);
  background: var(--surface, #222);
  color: var(--text);
  border: 1px solid var(--app-border);
  box-shadow: 0 6px 22px #0003;
  border-radius: 12px;
  padding: 6px;
}
.paper-tools button,
.paper-tools label {
  display: flex;
  justify-content: space-between;
  align-items: center;
  width: 100%;
  font-size: 13px;
  padding: 8px 12px;
  border-radius: 7px;
}
.paper-tools button:hover {
  background: var(--tint);
}
.paper-tools select {
  max-width: 65%;
  color: inherit;
  background: transparent;
}
.latex-toolbar .latex-icon-button {
  display: inline-flex;
  align-items: center;
  justify-content: center;
}
.review-link,
.pdf-save {
  display: inline-flex;
  gap: 4px;
  align-items: center;
  white-space: nowrap;
  background: var(--tint);
  border: 0;
  color: var(--focus);
  font-size: 12px;
  padding: 6px 8px;
  border-radius: 7px;
  cursor: pointer;
}
.pdf-save:disabled {
  background: none;
  color: var(--text-muted);
  cursor: default;
}
.save-error {
  padding: 9px 12px;
  font-size: 12px;
  background: #663527;
  color: #fff;
}
.save-error button {
  text-decoration: underline;
}
.latex-toolbar .fallback {
  display: none;
}
:deep(.window-workspace.compact) .latex-toolbar .fallback {
  display: inline-flex;
}
.latex-toolbar button,
.paper-tools button {
  cursor: pointer;
}
.paper-tools button:disabled {
  opacity: 0.5;
  cursor: default;
}
</style>

<style>
/* Dialogs and context menus can be teleported outside the workspace. */
:root {
  --latex-error: #efaaa3;
  --latex-success: #91cdaa;
  --latex-warning: #e6c688;
  --latex-number: #eda982;
  --latex-tag: #d9b0ef;
  --latex-error-bg: #362426;
}

:root[data-theme="light"] {
  --latex-error: #b52c28;
  --latex-success: #186a49;
  --latex-warning: #865607;
  --latex-number: #a44214;
  --latex-tag: #8036a0;
  --latex-error-bg: #fff1ef;
}
</style>
