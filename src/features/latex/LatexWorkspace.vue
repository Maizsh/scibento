<script setup lang="ts">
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
  ArrowLeft,
  Check,
  CircleAlert,
  Crosshair,
  Download,
  FileCode2,
  FileText,
  ImagePlus,
  ListChecks,
  LoaderCircle,
  MessageSquareText,
  Play,
  Save,
  ScrollText,
  Sparkles,
  Square,
  TriangleAlert,
  Wifi,
  WifiOff,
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

const props = withDefaults(
  defineProps<{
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
const offline = ref(window.localStorage.getItem("scibento.latexOffline") === "true");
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
const storedHiddenPanes = window.localStorage.getItem(
  "scibento.latexHiddenPanes",
);
const hiddenPaneIds = ref<string[]>(
  (() => {
    try {
      const parsed = storedHiddenPanes ? JSON.parse(storedHiddenPanes) : [];
      const validIds = new Set(latexWindows.map((window) => window.id));
      return Array.isArray(parsed)
        ? parsed.filter(
            (id): id is string =>
              typeof id === "string" && validIds.has(id),
          )
        : [];
    } catch {
      return [];
    }
  })(),
);
const chatMessages = ref<
  Array<{ id: number; role: "user" | "assistant"; content: string }>
>([]);
const chatInput = ref("");
const chatRunning = ref(false);
const chatThreadId = ref<string | null>(null);
const activeChatStreamId = ref<number | null>(null);
let nextChatMessageId = 1;
let chatGeneration = 0;

let saveTimer = 0;
let savePromise: Promise<boolean> | null = null;
let unlistenBuild: UnlistenFn | null = null;
let unlistenDelta: UnlistenFn | null = null;

const dirty = computed(
  () => Boolean(activeFilePath.value) && editorContent.value !== savedContent.value,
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
const hiddenWindows = computed(() =>
  latexWindows.filter((window) => hiddenPaneIds.value.includes(window.id)),
);
const canRequestCompileFix = computed(
  () =>
    !building.value &&
    Boolean(project.value) &&
    (diagnostics.value.length > 0 ||
      buildLog.value.length > 0 ||
      statusKind.value === "error"),
);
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
  if (savePromise) {
    await savePromise;
    if (editorContent.value === savedContent.value) {
      return true;
    }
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
      });
      if (activeFilePath.value === path) {
        savedContent.value = content;
        if (editorContent.value !== savedContent.value) {
          scheduleSave();
        }
      }
      void refreshCompletionContext();
      setStatus("已保存", "success");
      return true;
    } catch (error) {
      setStatus(errorMessage(error), "error");
      return false;
    } finally {
      saving.value = false;
      savePromise = null;
    }
  })();
  return savePromise;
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
  if (path === activeFilePath.value && editorContent.value === savedContent.value) {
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
    activeFilePath.value = path;
    editorContent.value = content;
    savedContent.value = content;
    setStatus("已打开", "idle");
    await nextTick();
  } catch (error) {
    setStatus(errorMessage(error), "error");
  } finally {
    editorLoading.value = false;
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
    const previousId = project.value?.id;
    const switchingProject = previousId !== payload.id;
    if (switchingProject) {
      chatGeneration += 1;
      chatMessages.value = [];
      chatInput.value = "";
      chatThreadId.value = null;
      activeChatStreamId.value = null;
      chatRunning.value = false;
      lastCompileEntry.value = "";
    }
    project.value = payload;
    window.localStorage.setItem("scibento.latexProject", payload.id);
    updateProjectSummary(payload);
    previewPath.value = payload.pdfPath;
    previewRevision.value = payload.lastCompiledAt ?? Date.now();
    diagnostics.value = [];
    buildLog.value = [];
    const previousPath = selectedTreePath.value;
    const keepPath = !switchingProject && treeContains(payload.files, previousPath)
      ? previousPath
      : "";
    const nextPath = preferredPath && treeContains(payload.files, preferredPath)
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
    const list = await invoke<LatexProjectSummary[]>("list_latex_projects");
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

function openProjectFromHome(projectId: string) {
  void withHomeBusy(async () => {
    await openProject(projectId);
  });
}

function openProjectFolder(path: string) {
  void withHomeBusy(async () => {
    const summary = await invoke<LatexProjectSummary>("open_latex_folder", {
      path,
    });
    storeProjectSummary(summary);
    await openProject(summary.id);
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
  template: "zh_article" | "en_article";
  parentPath: string;
}) {
  void withHomeBusy(async () => {
    const summary = await invoke<LatexProjectSummary>("create_latex_project", {
      name: request.name,
      template: request.template,
      parentPath: request.parentPath,
    });
    storeProjectSummary(summary);
    await openProject(summary.id, "main.tex");
  });
}

function importProjectArchive(sourcePath: string) {
  void withHomeBusy(async () => {
    const summary = await invoke<LatexProjectSummary>("import_latex_project", {
      sourcePath,
      name: null,
    });
    storeProjectSummary(summary);
    await openProject(summary.id, "main.tex");
  });
}

async function returnToProjects() {
  if (building.value) {
    return;
  }
  if (dirty.value && !(await saveCurrent())) {
    return;
  }
  homeVisible.value = true;
  homeError.value = "";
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
  hiddenPaneIds.value = hiddenPaneIds.value.filter((hiddenId) => hiddenId !== id);
  await nextTick();
  windowWorkspace.value?.activate(id);
  if (id === "chat") {
    chatPane.value?.focusInput();
  } else if (id === "editor") {
    editorRef.value?.focus();
  }
}

function paneIcon(id: string) {
  if (id === "editor") {
    return FileCode2;
  }
  if (id === "preview") {
    return FileText;
  }
  return MessageSquareText;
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
      await nextTick();
      chatPane.value?.focusInput();
    }
  }
}

function handleChatDelta(payload: DeltaPayload) {
  const currentProject = project.value;
  if (
    !currentProject ||
    !chatRunning.value ||
    payload.kind !== "assistant" ||
    !payload.delta ||
    payload.workspace_id !==
      `latex-chat-${currentProject.id.slice(0, 44)}`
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

async function insertImportedImages(
  paths: string[],
  range?: LatexTextRange,
) {
  const uniquePaths = Array.from(
    new Set(paths.filter(isInsertableImagePath)),
  );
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
    const stored = await storeBrowserFile(
      payload.file,
      extension,
      "pasted",
    );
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
        : activeFilePath.value || project.value.mainFile;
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
  if (!proposal || !project.value || building.value || compileFixLoading.value) {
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
    const activePath = activeFilePath.value || project.value.mainFile;
    const payload = await invoke<LatexProject>("open_latex_project", {
      projectId: project.value.id,
    });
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
    setStatus("Codex 修改已应用，正在重新编译", "working");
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
  building.value = true;
  const compileEntry =
    entryOverride && treeContains(project.value.files, entryOverride)
      ? entryOverride
      : activeFilePath.value || project.value.mainFile;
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
      if (result.diagnostics.length) {
        diagnosticsOpen.value = true;
      }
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
    windowWorkspace.value?.activate("preview");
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
  setStatus(
    `已定位到 ${location.path} · 第 ${location.line} 行`,
    "success",
  );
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
    setStatus(
      "源码在生成修改后发生了变化，请重新划词生成",
      "error",
    );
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
  setStatus(offline.value ? "已切换为离线编译" : "已切换为在线获取缺失宏包", "idle");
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
  window.localStorage.setItem("scibento.latexHiddenPanes", JSON.stringify(value));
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
      if (event.payload.projectId !== project.value?.id) {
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
  }
  void bootstrap();
});

onBeforeUnmount(() => {
  window.removeEventListener("keydown", handleWindowKeydown);
  if (saveTimer) {
    window.clearTimeout(saveTimer);
  }
  unlistenBuild?.();
  unlistenDelta?.();
  externalDropActive.value = false;
  if (building.value && project.value) {
    void invoke("cancel_latex_build", { projectId: project.value.id });
  }
});
</script>

<template>
  <div class="latex-workspace">
    <LatexProjectHome
      v-if="homeVisible"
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
      <header class="latex-workspace-bar">
        <button
          type="button"
          class="project-back-button"
          title="返回项目列表"
          :disabled="building"
          @click="returnToProjects"
        >
          <ArrowLeft :size="15" aria-hidden="true" />
          <span>项目</span>
        </button>
        <div class="project-context" :title="project?.rootPath">
          <FileCode2 :size="17" aria-hidden="true" />
          <div>
            <strong>{{ project?.name || "论文项目" }}</strong>
            <span>{{ project?.isExternal ? "本地文件夹" : "应用项目" }}</span>
          </div>
        </div>
        <div v-if="hiddenWindows.length" class="closed-pane-buttons">
          <button
            v-for="pane in hiddenWindows"
            :key="pane.id"
            type="button"
            class="open-pane-button"
            @click="openPane(pane.id)"
          >
            <component :is="paneIcon(pane.id)" :size="14" aria-hidden="true" />
            打开{{ pane.shortLabel ?? pane.title }}
          </button>
        </div>
        <div class="toolbar-spacer"></div>
      </header>
      <WindowWorkspace
      ref="windowWorkspace"
      :windows="latexWindows"
      v-model:hidden-ids="hiddenPaneIds"
      storage-key="scibento.latexWindowLayout"
      default-active="editor"
      :compact-breakpoint="1010"
    >
      <template #editor>
        <section class="latex-editor-window" aria-label="LaTeX 编辑器">
          <header class="latex-toolbar">
            <WorkspaceDragHandle window-id="editor" label="移动 LaTeX 编辑器窗口" />
            <div class="pane-toolbar-title">
              <FileCode2 :size="17" aria-hidden="true" />
              <span>编辑器</span>
            </div>
            <Button
              variant="ghost"
              size="icon-sm"
              type="button"
              class="latex-icon-button"
              aria-label="导出项目压缩包"
              title="导出项目"
              :disabled="building"
              @click="exportProject"
            >
              <Download :size="15" aria-hidden="true" />
            </Button>
            <Button
              variant="ghost"
              size="icon-sm"
              type="button"
              class="latex-icon-button"
              aria-label="插入图片"
              title="插入图片"
              :disabled="building || imageActionBusy || !project"
              @click="chooseImageToInsert"
            >
              <LoaderCircle
                v-if="imageActionBusy"
                :size="15"
                class="spin"
                aria-hidden="true"
              />
              <ImagePlus v-else :size="15" aria-hidden="true" />
            </Button>

            <div class="toolbar-spacer"></div>

            <Button
              variant="ghost"
              size="sm"
              type="button"
              class="latex-tool-button"
              :disabled="!dirty || saving"
              title="保存 (Ctrl+S)"
              @click="saveCurrent()"
            >
              <LoaderCircle v-if="saving" :size="14" class="spin" aria-hidden="true" />
              <Save v-else :size="14" aria-hidden="true" />
              <span>保存</span>
            </Button>
            <Button
              size="sm"
              type="button"
              class="latex-compile-button"
              :class="{ dangerous: building }"
              :title="building ? '停止编译' : '编译 (Ctrl+Enter)'"
              @click="building ? cancelBuild() : compileProject()"
            >
              <Square v-if="building" :size="13" fill="currentColor" aria-hidden="true" />
              <Play v-else :size="14" fill="currentColor" aria-hidden="true" />
              <span>{{ building ? "停止" : "编译" }}</span>
            </Button>
            <Button
              variant="ghost"
              size="icon-sm"
              type="button"
              class="latex-icon-button"
              :class="{ active: offline }"
              :aria-pressed="offline"
              :aria-label="offline ? '关闭离线编译' : '启用离线编译'"
              :title="offline ? '离线编译：仅使用已缓存宏包' : '在线编译：自动缓存缺失宏包'"
              @click="toggleOffline"
            >
              <WifiOff v-if="offline" :size="15" aria-hidden="true" />
              <Wifi v-else :size="15" aria-hidden="true" />
            </Button>
            <Button
              variant="ghost"
              size="icon-sm"
              type="button"
              class="latex-icon-button"
              aria-label="同步到 PDF"
              title="同步到 PDF (Ctrl+Shift+L)"
              :disabled="building || !previewPath || !activeFilePath"
              @click="forwardSync"
            >
              <Crosshair :size="15" aria-hidden="true" />
            </Button>
            <Button
              variant="ghost"
              size="icon-sm"
              type="button"
              class="latex-icon-button"
              :class="{ active: diagnosticsOpen }"
              :aria-pressed="diagnosticsOpen"
              aria-label="切换编译诊断"
              title="编译诊断"
              @click="toggleDiagnostics()"
            >
              <ListChecks :size="15" aria-hidden="true" />
              <span
                v-if="errorCount + warningCount"
                class="diagnostic-count"
                :class="{ error: errorCount }"
              >
                {{ errorCount + warningCount }}
              </span>
            </Button>
            <Button
              variant="ghost"
              size="icon-sm"
              type="button"
              class="latex-icon-button"
              aria-label="关闭编辑器"
              title="关闭编辑器"
              @click="closePane('editor')"
            >
              <X :size="15" aria-hidden="true" />
            </Button>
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

          <div class="latex-editor-body">
            <LatexFileTree
              v-if="project"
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
                v-else-if="activeFilePath"
                v-show="!activeAssetPath"
                ref="editorRef"
                v-model="editorContent"
                :file-path="activeFilePath"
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
              <div class="diagnostic-tabs" role="tablist" aria-label="诊断视图">
                <button
                  type="button"
                  role="tab"
                  :aria-selected="diagnosticTab === 'problems'"
                  :class="{ active: diagnosticTab === 'problems' }"
                  @click="diagnosticTab = 'problems'"
                >
                  <ListChecks :size="14" aria-hidden="true" />
                  问题
                  <span v-if="diagnostics.length">{{ diagnostics.length }}</span>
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
                  Codex 修复
                </button>
                <button
                  type="button"
                  class="panel-close"
                  aria-label="关闭诊断"
                  title="关闭"
                  @click="diagnosticsOpen = false; closeCompileFix()"
                >
                  <X :size="14" />
                </button>
              </div>
            </header>

            <section
              v-if="compileFixOpen"
              class="compile-fix-panel"
              aria-label="Codex 编译修复"
            >
              <div v-if="compileFixLoading && !compileFixProposal" class="compile-fix-state">
                <LoaderCircle :size="16" class="spin" aria-hidden="true" />
                正在分析编译错误和项目源码
              </div>
              <p v-else-if="compileFixError" class="compile-fix-error" role="alert">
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
                  {{ item.file ? `${item.file}${item.line ? `:${item.line}` : ""}` : item.severity }}
                </span>
                <span class="diagnostic-message">{{ item.message }}</span>
              </button>
              <p v-if="!diagnostics.length" class="diagnostics-empty">
                暂无错误或警告
              </p>
            </div>

            <pre v-else class="build-log">{{ buildLog.length ? buildLog.join("\n") : "暂无编译日志" }}</pre>
          </section>

          <footer class="latex-statusbar">
            <span class="active-path" :title="selectedTreePath">
              {{ selectedTreePath || "未选择文件" }}
            </span>
            <span v-if="activeFilePath" class="save-state" :class="{ dirty }">
              {{ saving ? "保存中…" : dirty ? "未保存" : "已保存" }}
            </span>
            <span class="toolbar-spacer"></span>
            <span class="build-status" :class="statusKind">{{ statusMessage }}</span>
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
            <WorkspaceDragHandle window-id="preview" label="移动编译预览窗口" />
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
          @send="sendChat"
          @close="closePane('chat')"
        >
          <template #drag-handle>
            <WorkspaceDragHandle window-id="chat" label="移动论文写作对话窗口" />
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
  flex-direction: column;
  width: 100%;
  height: 100%;
  min-width: 0;
  min-height: 0;
  overflow: hidden;
  background: #181818;
}

.latex-workspace > :deep(.window-workspace) {
  flex: 1 1 auto;
  min-height: 0;
}

.latex-workspace-bar {
  display: flex;
  align-items: center;
  gap: 7px;
  flex: none;
  min-width: 0;
  height: 40px;
  padding: 0 9px;
  border-bottom: 1px solid #303030;
  background: #202020;
}

.closed-pane-buttons {
  display: flex;
  align-items: center;
  gap: 5px;
  min-width: 0;
  margin-left: 8px;
  padding-left: 10px;
  border-left: 1px solid #353535;
}

.open-pane-button {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  height: 28px;
  padding: 0 9px;
  border: 1px solid #46578b;
  border-radius: 7px;
  background: #273350;
  color: #bdcaf1;
  cursor: pointer;
  font-size: 11px;
  font-weight: 560;
}

.open-pane-button:hover {
  background: #33456f;
  color: #fff;
}

.pane-toolbar-title {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  flex: none;
  color: #9eb1ec;
  font-size: 11px;
  font-weight: 600;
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
  background: #181818;
  color: #e5e5e5;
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
  border-bottom: 1px solid #303030;
  background: #222;
}

.project-back-button {
  display: flex;
  align-items: center;
  gap: 4px;
  flex: none;
  height: 30px;
  padding: 0 7px;
  border: 0;
  border-radius: 7px;
  background: transparent;
  color: #a9a9a9;
  cursor: pointer;
  font-size: 11px;
}

.project-back-button:hover:not(:disabled) {
  background: #343434;
  color: #f1f1f1;
}

.project-back-button:disabled {
  opacity: 0.4;
  cursor: wait;
}

.project-context {
  display: flex;
  align-items: center;
  gap: 7px;
  flex: 0 1 190px;
  min-width: 0;
  color: #a8b9f6;
}

.project-context > svg {
  flex: none;
}

.project-context div {
  display: grid;
  min-width: 0;
}

.project-context strong,
.project-context span {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.project-context strong {
  color: #e0e0e0;
  font-size: 11px;
  font-weight: 600;
}

.project-context span {
  color: #777;
  font-size: 9px;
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
  color: #aaa;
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
  background: #343434;
  color: #f1f1f1;
}

.latex-tool-button:disabled {
  opacity: 0.35;
}

.latex-compile-button {
  flex: none;
  height: 30px;
  padding: 0 10px;
  border: 1px solid #4e6ad0;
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
  border-color: #8e4b45;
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
  color: #999;
  cursor: pointer;
}

.panel-close:hover {
  background: #3a3a3a;
  color: #fff;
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
  background: #181818;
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
  color: #858585;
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
  border: 1px solid #6a82c7;
  background: rgb(25 29 40 / 88%);
  color: #dce5ff;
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
  border-top: 1px solid #383838;
  background: #1d1d1d;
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
  border-bottom: 1px solid #323232;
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
  border: 1px solid #4c5f9a;
  border-radius: 6px;
  background: #293657;
  color: #bdcbf5;
  cursor: pointer;
  font-size: 10px;
  font-weight: 600;
}

.compile-fix-trigger:hover:not(:disabled) {
  background: #33456f;
  color: #fff;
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
  border-bottom: 1px solid #343742;
  background: #1b1d23;
}

.compile-fix-state {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 12px 4px;
  color: #9eaee0;
  font-size: 11px;
}

.compile-fix-error {
  display: flex;
  align-items: flex-start;
  gap: 7px;
  margin: 0;
  padding: 8px 9px;
  border: 1px solid #593c3c;
  border-radius: 7px;
  background: #2c2020;
  color: #efaaa3;
  font-size: 11px;
  line-height: 1.5;
}

.compile-fix-summary {
  display: flex;
  align-items: flex-start;
  gap: 6px;
  color: #bdcbf5;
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
  color: #7f8492;
  font-size: 10px;
}

.compile-fix-edits code {
  overflow: hidden;
  color: #aebff2;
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
  border: 1px solid #393d49;
  border-radius: 7px;
  outline: 0;
  background: #16181d;
  color: #e1e1e1;
  font-family: "JetBrains Mono", "Cascadia Code", Consolas, monospace;
  font-size: 11px;
  line-height: 1.5;
}

.compile-fix-edits textarea:focus {
  border-color: #5a72b8;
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
  border: 1px solid #40434d;
  border-radius: 7px;
  background: #292b32;
  color: #c7c7c7;
  cursor: pointer;
  font-size: 11px;
}

.compile-fix-actions button:hover:not(:disabled) {
  background: #343740;
  color: #fff;
}

.compile-fix-actions button.primary {
  border-color: #526eb8;
  background: #36508d;
  color: #f5f7ff;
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
  color: #888;
  cursor: pointer;
  font-size: 11px;
}

.diagnostic-tabs button.active {
  background: #303030;
  color: #e5e5e5;
}

.diagnostic-tabs button span {
  padding: 1px 4px;
  border-radius: 999px;
  background: #404040;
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
  color: #c8c8c8;
  cursor: pointer;
  font-size: 11px;
  line-height: 1.45;
  text-align: left;
}

.diagnostic-row:hover {
  background: #2c2c2c;
}

.diagnostic-row.error {
  color: #efaaa3;
}

.diagnostic-row.warning {
  color: #ddbe83;
}

.diagnostic-location {
  overflow: hidden;
  color: #9da8cf;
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
  color: #7d7d7d;
  font-size: 11px;
  text-align: center;
}

.build-log {
  padding: 9px 11px 14px;
  color: #aeb9df;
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
  border-top: 1px solid #2c2c2c;
  background: #202020;
  color: #7f7f7f;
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
  color: #6fa38f;
}

.save-state.dirty {
  color: #d3a55f;
}

.build-status {
  flex: 1 1 auto;
  overflow: hidden;
  text-align: right;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.build-status.success {
  color: #75b89f;
}

.build-status.error {
  color: #e8968f;
}

.build-status.working {
  color: #a8b9f6;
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
  .latex-tool-button span,
  .project-context {
    display: none;
  }

  .latex-editor-body {
    grid-template-columns: 222px minmax(0, 1fr);
  }
}

@container (max-width: 460px) {
  .project-back-button span {
    display: none;
  }

  .latex-editor-body {
    grid-template-columns: 194px minmax(0, 1fr);
  }
}

@media (prefers-reduced-motion: reduce) {
  .spin {
    animation-duration: 0.01ms !important;
  }
}
</style>
