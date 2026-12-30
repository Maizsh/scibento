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
import { open } from "@tauri-apps/plugin-dialog";
import {
  ArrowDownAZ,
  Check,
  ChevronsDownUp,
  ChevronsUpDown,
  ClipboardPaste,
  Copy,
  Eye,
  EyeOff,
  FilePlus2,
  FolderPlus,
  ImagePlus,
  Pencil,
  Scissors,
  Search,
  Trash2,
  X,
} from "lucide-vue-next";
import { Button } from "@/components/ui/button";
import {
  collectFolderPaths,
  filterAndSortLatexTree,
  findLatexNode,
  flattenTree,
  isAssetFile,
  isSupportedFile,
  isTextFile,
  joinRelativePath,
  parentDirectory,
} from "./fileTree";
import {
  clearDraggingAssetPaths,
  setDraggingAssetPaths,
} from "./imageInsert";
import LatexTreeNode from "./LatexTreeNode.vue";
import type {
  LatexEntryMutation,
  LatexFileNode,
  LatexTreeChange,
} from "./types";

type EntryMode = "create-file" | "create-folder" | "rename" | null;
type ClipboardMode = "copy" | "cut";
type TreeSortMode = "folders" | "name";

const props = defineProps<{
  projectId: string;
  nodes: LatexFileNode[];
  selectedPath: string;
  mainFile: string;
  beforeChange?: () => Promise<boolean>;
}>();

const emit = defineEmits<{
  open: [node: LatexFileNode];
  changed: [change: LatexTreeChange];
  error: [message: string];
  "drop-files": [payload: { files: File[]; directory: string }];
}>();

const entryInput = ref<HTMLInputElement | null>(null);
const entryMode = ref<EntryMode>(null);
const entryDraft = ref("");
const entryError = ref("");
const busy = ref(false);
const searchQuery = ref("");
const sortMode = ref<TreeSortMode>(
  window.localStorage.getItem("scibento.latexTreeSort") === "name"
    ? "name"
    : "folders",
);
const showUnsupported = ref(
  window.localStorage.getItem("scibento.latexTreeShowUnsupported") !== "false",
);
const expandedPaths = ref<string[]>([]);
const selectedPaths = ref<string[]>([]);
const selectionAnchor = ref("");
const clipboard = ref<{
  mode: ClipboardMode;
  paths: string[];
} | null>(null);
const draggingPaths = ref<string[]>([]);
const dropTargetPath = ref<string | null>(null);
const directoryDropActive = ref(false);
const contextMenu = ref<{ x: number; y: number; nodePath: string } | null>(
  null,
);
let initialized = false;

const filteredNodes = computed(() =>
  filterAndSortLatexTree(
    props.nodes,
    searchQuery.value,
    showUnsupported.value,
    sortMode.value,
  ),
);
const searchActive = computed(() => Boolean(searchQuery.value.trim()));
const visibleFlatNodes = computed(() => flattenTree(filteredNodes.value));
const visibleFolderPaths = computed(() => collectFolderPaths(filteredNodes.value));
const allFoldersExpanded = computed(
  () =>
    visibleFolderPaths.value.length > 0 &&
    visibleFolderPaths.value.every((path) =>
      expandedPaths.value.includes(path),
    ),
);
const selectedNodes = computed(() =>
  selectedPaths.value
    .map((path) => findLatexNode(props.nodes, path))
    .filter((node): node is LatexFileNode => Boolean(node)),
);
const selectedNode = computed(() =>
  selectedNodes.value.length === 1 ? selectedNodes.value[0] : null,
);
const menuNode = computed(() =>
  contextMenu.value
    ? findLatexNode(props.nodes, contextMenu.value.nodePath)
    : null,
);

function isProtectedPath(path: string): boolean {
  const node = findLatexNode(props.nodes, path);
  if (!node) {
    return true;
  }
  return (
    path === props.mainFile ||
    (node.kind === "folder" && props.mainFile.startsWith(`${path}/`))
  );
}

const canModifySingle = computed(
  () =>
    selectedPathList().length > 0 &&
    selectedNode.value !== null &&
    !isProtectedPath(selectedNode.value.path),
);
const deletablePaths = computed(() =>
  selectedPaths.value.filter((path) => !isProtectedPath(path)),
);
const canDelete = computed(
  () => !busy.value && deletablePaths.value.length > 0,
);
const canUseClipboard = computed(
  () =>
    !busy.value &&
    selectedPaths.value.some((path) => !isProtectedPath(path)),
);

function selectedPathList(): string[] {
  return selectedPaths.value.filter((path) =>
    Boolean(findLatexNode(props.nodes, path)),
  );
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
  return "文件操作未能完成";
}

function baseDirectory(): string {
  const nodes = selectedNodes.value;
  if (!nodes.length) {
    return "";
  }
  if (nodes.length === 1) {
    return nodes[0].kind === "folder"
      ? nodes[0].path
      : parentDirectory(nodes[0].path);
  }
  const firstFolder = nodes.find((node) => node.kind === "folder");
  return firstFolder
    ? firstFolder.path
    : parentDirectory(nodes[0].path);
}

function pasteDirectory(): string {
  const nodes = selectedNodes.value;
  if (nodes.length === 1 && nodes[0].kind === "folder") {
    return nodes[0].path;
  }
  return baseDirectory();
}

function clearSelection() {
  selectedPaths.value = [];
  selectionAnchor.value = "";
}

function handleSelect(
  node: LatexFileNode,
  modifiers: { toggle: boolean; range: boolean },
) {
  closeContextMenu();
  if (modifiers.range && selectionAnchor.value) {
    const paths = visibleFlatNodes.value.map((item) => item.path);
    const anchorIndex = paths.indexOf(selectionAnchor.value);
    const targetIndex = paths.indexOf(node.path);
    if (anchorIndex >= 0 && targetIndex >= 0) {
      const start = Math.min(anchorIndex, targetIndex);
      const end = Math.max(anchorIndex, targetIndex);
      selectedPaths.value = paths.slice(start, end + 1);
      return;
    }
  }
  if (modifiers.toggle) {
    if (selectedPaths.value.includes(node.path)) {
      selectedPaths.value = selectedPaths.value.filter(
        (path) => path !== node.path,
      );
    } else {
      selectedPaths.value = [...selectedPaths.value, node.path];
    }
    selectionAnchor.value = node.path;
    return;
  }
  selectedPaths.value = [node.path];
  selectionAnchor.value = node.path;
  if (node.kind === "folder") {
    if (!searchActive.value) {
      toggleExpanded(node.path);
    }
    return;
  }
  if (isSupportedFile(node.path)) {
    emit("open", node);
  }
}

function toggleExpanded(path: string) {
  if (expandedPaths.value.includes(path)) {
    expandedPaths.value = expandedPaths.value.filter((item) => item !== path);
  } else {
    expandedPaths.value = [...expandedPaths.value, path];
  }
}

function toggleExpandAll() {
  expandedPaths.value = allFoldersExpanded.value
    ? []
    : [...visibleFolderPaths.value];
}

function toggleSortMode() {
  sortMode.value = sortMode.value === "folders" ? "name" : "folders";
}

function toggleUnsupported() {
  showUnsupported.value = !showUnsupported.value;
}

function focusEntry(selectStem: boolean) {
  void nextTick(() => {
    const input = entryInput.value;
    if (!input) {
      return;
    }
    input.focus();
    if (selectStem) {
      const slash = input.value.lastIndexOf("/");
      const dot = input.value.lastIndexOf(".");
      const end = dot > slash ? dot : input.value.length;
      input.setSelectionRange(slash + 1, end);
    }
  });
}

function startCreate(kind: "file" | "folder") {
  if (busy.value) {
    return;
  }
  entryMode.value = kind === "file" ? "create-file" : "create-folder";
  entryDraft.value = joinRelativePath(
    baseDirectory(),
    kind === "file" ? "section.tex" : "new-folder",
  );
  entryError.value = "";
  focusEntry(true);
}

function startRename(path?: string) {
  const target = path ?? selectedNode.value?.path ?? "";
  const node = findLatexNode(props.nodes, target);
  if (!node || busy.value || isProtectedPath(node.path)) {
    return;
  }
  if (!selectedPaths.value.includes(node.path)) {
    selectedPaths.value = [node.path];
  }
  entryMode.value = "rename";
  entryDraft.value = node.path;
  entryError.value = "";
  focusEntry(true);
}

function cancelEntry() {
  entryMode.value = null;
  entryDraft.value = "";
  entryError.value = "";
}

async function pathAvailable(path: string, ignorePath?: string) {
  return invoke<boolean>("check_latex_path_available", {
    projectId: props.projectId,
    path,
    ignorePath: ignorePath ?? null,
  });
}

async function submitEntry() {
  const mode = entryMode.value;
  const target = entryDraft.value.trim();
  if (!mode || !target || busy.value) {
    return;
  }
  entryError.value = "";
  try {
    if (mode === "rename" && target === selectedNode.value?.path) {
      cancelEntry();
      return;
    }
    if (
      !(await pathAvailable(
        target,
        mode === "rename" ? selectedNode.value?.path : undefined,
      ))
    ) {
      entryError.value = "目标位置已经存在同名文件或文件夹";
      return;
    }
    if (props.beforeChange && !(await props.beforeChange())) {
      return;
    }
    busy.value = true;
    if (mode === "rename" && selectedNode.value) {
      const previous = selectedNode.value;
      await invoke("rename_latex_entry", {
        projectId: props.projectId,
        oldPath: previous.path,
        newPath: target,
      });
      let openPath: string | null = null;
      if (previous.kind === "file" && props.selectedPath === previous.path) {
        openPath = target;
      } else if (
        previous.kind === "folder" &&
        props.selectedPath.startsWith(`${previous.path}/`)
      ) {
        openPath = `${target}${props.selectedPath.slice(previous.path.length)}`;
      }
      selectedPaths.value = [target];
      emit("changed", { openPath });
    } else {
      await invoke("create_latex_entry", {
        projectId: props.projectId,
        path: target,
        kind: mode === "create-folder" ? "folder" : "file",
      });
      selectedPaths.value = [target];
      emit("changed", {
        openPath: mode === "create-file" ? target : null,
      });
    }
    cancelEntry();
  } catch (error) {
    const message = errorMessage(error);
    entryError.value = message;
    emit("error", message);
  } finally {
    busy.value = false;
  }
}

async function deleteSelection(paths = deletablePaths.value) {
  if (!paths.length || busy.value) {
    return;
  }
  const label =
    paths.length === 1
      ? `确认删除 ${paths[0]}？`
      : `确认删除选中的 ${paths.length} 项？`;
  if (!window.confirm(label)) {
    return;
  }
  try {
    if (props.beforeChange && !(await props.beforeChange())) {
      return;
    }
    busy.value = true;
    const result = await invoke<LatexEntryMutation>("delete_latex_entries", {
      projectId: props.projectId,
      paths,
    });
    clearSelection();
    emit("changed", {
      openPath: null,
      updatedReferences: result.updatedReferences,
    });
  } catch (error) {
    emit("error", errorMessage(error));
  } finally {
    busy.value = false;
  }
}

function copySelection(mode: ClipboardMode) {
  const paths = selectedPaths.value.filter((path) => !isProtectedPath(path));
  if (!paths.length) {
    return;
  }
  clipboard.value = { mode, paths: [...paths] };
  closeContextMenu();
}

async function pasteClipboard(
  targetDirectory = pasteDirectory(),
  fallbackSelection?: string[],
) {
  const pending = clipboard.value;
  const paths = fallbackSelection ?? pending?.paths ?? [];
  const copyOperation = pending?.mode === "copy";
  if (!paths.length || busy.value) {
    return;
  }
  try {
    if (props.beforeChange && !(await props.beforeChange())) {
      return;
    }
    busy.value = true;
    const command = copyOperation
      ? "copy_latex_entries"
      : "move_latex_entries";
    const result = await invoke<LatexEntryMutation>(command, {
      projectId: props.projectId,
      paths,
      targetDirectory,
    });
    selectedPaths.value = result.paths;
    selectionAnchor.value = result.paths[0] ?? "";
    if (!copyOperation) {
      clipboard.value = null;
    }
    const firstPath = result.paths[0] ?? "";
    emit("changed", {
      openPath: firstPath && isTextFile(firstPath) ? firstPath : null,
      updatedReferences: result.updatedReferences,
    });
  } catch (error) {
    emit("error", errorMessage(error));
  } finally {
    busy.value = false;
    closeContextMenu();
  }
}

async function mutateDroppedEntries(
  targetDirectory: string,
  paths: string[],
  copyMode: boolean,
) {
  clipboard.value = {
    mode: copyMode ? "copy" : "cut",
    paths: [...paths],
  };
  await pasteClipboard(targetDirectory, paths);
}

async function importAssets() {
  if (busy.value) {
    return;
  }
  try {
    const selected = await open({
      multiple: true,
      directory: false,
      filters: [
        {
          name: "LaTeX 资源",
          extensions: ["png", "jpg", "jpeg", "pdf", "eps"],
        },
      ],
    });
    const paths = (Array.isArray(selected) ? selected : selected ? [selected] : []).filter(
      (path): path is string => typeof path === "string",
    );
    if (!paths.length) {
      return;
    }
    if (props.beforeChange && !(await props.beforeChange())) {
      return;
    }
    const selectedFolder = selectedNodes.value.find(
      (node) => node.kind === "folder",
    );
    const directory = selectedFolder?.path || "figures";
    busy.value = true;
    const imported: string[] = [];
    for (const sourcePath of paths) {
      imported.push(
        await invoke<string>("import_latex_asset", {
          projectId: props.projectId,
          directory,
          sourcePath,
        }),
      );
    }
    if (imported[0]) {
      selectedPaths.value = [imported[0]];
      selectionAnchor.value = imported[0];
    }
    emit("changed", { openPath: imported[0] ?? null });
  } catch (error) {
    emit("error", errorMessage(error));
  } finally {
    busy.value = false;
  }
}

function openContextMenu(node: LatexFileNode, event: MouseEvent) {
  if (!selectedPaths.value.includes(node.path)) {
    selectedPaths.value = [node.path];
    selectionAnchor.value = node.path;
  }
  contextMenu.value = {
    x: Math.min(event.clientX, window.innerWidth - 188),
    y: Math.min(event.clientY, window.innerHeight - 250),
    nodePath: node.path,
  };
}

function closeContextMenu() {
  contextMenu.value = null;
}

function handleDocumentPointerDown(event: PointerEvent) {
  if (
    contextMenu.value &&
    !(event.target as Element | null)?.closest(".tree-context-menu")
  ) {
    closeContextMenu();
  }
}

function handleDragStart(node: LatexFileNode, event: DragEvent) {
  const paths = (
    selectedPaths.value.includes(node.path)
      ? selectedPaths.value
      : [node.path]
  ).filter((path) => !isProtectedPath(path));
  if (!paths.length) {
    event.preventDefault();
    return;
  }
  draggingPaths.value = paths;
  if (event.dataTransfer) {
    event.dataTransfer.effectAllowed = "copyMove";
    event.dataTransfer.setData(
      "application/x-scibento-latex-paths",
      JSON.stringify(paths),
    );
    const assetPaths = paths.filter(isAssetFile);
    setDraggingAssetPaths(assetPaths);
    if (assetPaths.length) {
      event.dataTransfer.setData(
        "application/x-scibento-latex-asset-paths",
        JSON.stringify(assetPaths),
      );
    }
    event.dataTransfer.setData("text/plain", paths.join("\n"));
  }
}

function droppedPaths(event: DragEvent): string[] {
  const raw =
    event.dataTransfer?.getData("application/x-scibento-latex-paths") || "";
  if (raw) {
    try {
      const parsed = JSON.parse(raw);
      if (Array.isArray(parsed)) {
        return parsed.filter(
          (path): path is string =>
            typeof path === "string" &&
            Boolean(findLatexNode(props.nodes, path)) &&
            !isProtectedPath(path),
        );
      }
    } catch {
      // Fall back to the in-memory drag state.
    }
  }
  return draggingPaths.value.filter((path) => !isProtectedPath(path));
}

type TreeDropKind = "files" | "entries";

function treeDropKind(event: DragEvent): TreeDropKind | null {
  const types = Array.from(event.dataTransfer?.types ?? []);
  if (
    types.includes("Files") ||
    Boolean(event.dataTransfer?.files?.length)
  ) {
    return "files";
  }
  if (
    types.includes("application/x-scibento-latex-paths") ||
    draggingPaths.value.length > 0
  ) {
    return "entries";
  }
  return null;
}

function resolveDropTarget(event: DragEvent): {
  highlightPath: string | null;
  directory: string;
} {
  const targetElement = event.target as Element | null;
  let row = targetElement?.closest<HTMLElement>(
    ".tree-row[data-tree-directory]",
  );
  if (!row) {
    row =
      targetElement
        ?.closest(".tree-node")
        ?.querySelector<HTMLElement>(":scope > .tree-row[data-tree-directory]") ??
      null;
  }
  if (!row) {
    return { highlightPath: null, directory: "" };
  }
  const directory = row.dataset.treeDirectory ?? "";
  return {
    highlightPath: directory || null,
    directory,
  };
}

function clearTreeDropState() {
  dropTargetPath.value = null;
  directoryDropActive.value = false;
}

function handlePanelDragEnter(event: DragEvent) {
  if (!treeDropKind(event)) {
    return;
  }
  event.preventDefault();
  event.stopPropagation();
}

function handlePanelDragOver(event: DragEvent) {
  const kind = treeDropKind(event);
  if (!kind) {
    return;
  }
  event.preventDefault();
  event.stopPropagation();
  const target = resolveDropTarget(event);
  dropTargetPath.value = target.highlightPath;
  directoryDropActive.value = target.highlightPath === null;
  if (event.dataTransfer) {
    event.dataTransfer.dropEffect =
      kind === "entries" && !(event.ctrlKey || event.metaKey)
        ? "move"
        : "copy";
  }
}

function handlePanelDragLeave(event: DragEvent) {
  const current = event.currentTarget as HTMLElement | null;
  const related = event.relatedTarget as Node | null;
  if (current && related && current.contains(related)) {
    return;
  }
  clearTreeDropState();
}

function handlePanelDrop(event: DragEvent) {
  const kind = treeDropKind(event);
  if (!kind) {
    return;
  }
  event.preventDefault();
  event.stopPropagation();
  const target = resolveDropTarget(event);
  clearTreeDropState();
  closeContextMenu();
  if (kind === "files") {
    const files = Array.from(event.dataTransfer?.files ?? []);
    draggingPaths.value = [];
    if (!files.length) {
      return;
    }
    emit("drop-files", {
      files,
      directory: target.directory,
    });
    return;
  }
  const paths = droppedPaths(event);
  draggingPaths.value = [];
  if (!paths.length) {
    return;
  }
  void mutateDroppedEntries(
    target.directory,
    paths,
    event.ctrlKey || event.metaKey,
  );
}

function handleTreeKeydown(event: KeyboardEvent) {
  const target = event.target as HTMLElement | null;
  if (
    target &&
    ["INPUT", "TEXTAREA", "SELECT"].includes(target.tagName)
  ) {
    return;
  }
  const shortcut = event.ctrlKey || event.metaKey;
  const key = event.key.toLowerCase();
  if (event.key === "Escape") {
    closeContextMenu();
    cancelEntry();
  } else if (shortcut && key === "c") {
    event.preventDefault();
    copySelection("copy");
  } else if (shortcut && key === "x") {
    event.preventDefault();
    copySelection("cut");
  } else if (shortcut && key === "v") {
    event.preventDefault();
    void pasteClipboard();
  } else if (shortcut && key === "a") {
    event.preventDefault();
    selectedPaths.value = visibleFlatNodes.value
      .filter((node) => !isProtectedPath(node.path))
      .map((node) => node.path);
    selectionAnchor.value = selectedPaths.value[0] ?? "";
  } else if (event.key === "Delete" && canDelete.value) {
    event.preventDefault();
    void deleteSelection();
  }
}

watch(
  () => props.nodes,
  (nodes) => {
    const allPaths = new Set(flattenTree(nodes).map((node) => node.path));
    const folderPaths = collectFolderPaths(nodes);
    const validExpanded = expandedPaths.value.filter((path) =>
      allPaths.has(path),
    );
    expandedPaths.value = initialized
      ? validExpanded
      : nodes.filter((node) => node.kind === "folder").map((node) => node.path);
    initialized = true;
    selectedPaths.value = selectedPaths.value.filter((path) =>
      allPaths.has(path),
    );
    if (!selectedPaths.value.length && props.selectedPath && allPaths.has(props.selectedPath)) {
      selectedPaths.value = [props.selectedPath];
      selectionAnchor.value = props.selectedPath;
    }
    if (searchActive.value) {
      expandedPaths.value = folderPaths;
    }
  },
  { immediate: true, deep: false },
);

watch(
  () => props.selectedPath,
  (path) => {
    if (path && findLatexNode(props.nodes, path) && !selectedPaths.value.includes(path)) {
      selectedPaths.value = [path];
      selectionAnchor.value = path;
    }
  },
);

watch(sortMode, (value) => {
  window.localStorage.setItem("scibento.latexTreeSort", value);
});

watch(showUnsupported, (value) => {
  window.localStorage.setItem(
    "scibento.latexTreeShowUnsupported",
    String(value),
  );
});

function handleDocumentDragEnd() {
  draggingPaths.value = [];
  clearDraggingAssetPaths();
  clearTreeDropState();
}

onMounted(() => {
  document.addEventListener("pointerdown", handleDocumentPointerDown);
  document.addEventListener("dragend", handleDocumentDragEnd);
});

onBeforeUnmount(() => {
  document.removeEventListener("pointerdown", handleDocumentPointerDown);
  document.removeEventListener("dragend", handleDocumentDragEnd);
  draggingPaths.value = [];
  clearTreeDropState();
  clearDraggingAssetPaths();
});
</script>

<template>
  <aside
    class="latex-file-tree"
    aria-label="LaTeX 项目文件"
    tabindex="0"
    @keydown="handleTreeKeydown"
    @dragenter.capture="handlePanelDragEnter"
    @dragover.capture="handlePanelDragOver"
    @dragleave.capture="handlePanelDragLeave"
    @drop.capture="handlePanelDrop"
  >
    <div class="tree-header">
      <strong>项目文件</strong>
      <div class="tree-tools">
        <Button
          variant="ghost"
          size="icon-xs"
          type="button"
          class="tree-tool"
          aria-label="新建文件"
          title="新建文件"
          :disabled="busy"
          @click="startCreate('file')"
        >
          <FilePlus2 :size="14" aria-hidden="true" />
        </Button>
        <Button
          variant="ghost"
          size="icon-xs"
          type="button"
          class="tree-tool"
          aria-label="新建文件夹"
          title="新建文件夹"
          :disabled="busy"
          @click="startCreate('folder')"
        >
          <FolderPlus :size="14" aria-hidden="true" />
        </Button>
        <Button
          variant="ghost"
          size="icon-xs"
          type="button"
          class="tree-tool"
          aria-label="导入图片或 PDF"
          title="导入资源"
          :disabled="busy"
          @click="importAssets"
        >
          <ImagePlus :size="14" aria-hidden="true" />
        </Button>
        <Button
          variant="ghost"
          size="icon-xs"
          type="button"
          class="tree-tool"
          aria-label="重命名"
          title="重命名"
          :disabled="busy || !canModifySingle"
          @click="startRename()"
        >
          <Pencil :size="13" aria-hidden="true" />
        </Button>
        <Button
          variant="ghost"
          size="icon-xs"
          type="button"
          class="tree-tool"
          aria-label="删除"
          title="删除"
          :disabled="!canDelete"
          @click="deleteSelection()"
        >
          <Trash2 :size="13" aria-hidden="true" />
        </Button>
      </div>
    </div>

    <div class="tree-filter-row">
      <label class="tree-search">
        <Search :size="12" aria-hidden="true" />
        <input
          v-model="searchQuery"
          type="search"
          aria-label="搜索项目文件"
          placeholder="搜索文件"
        />
        <button
          v-if="searchQuery"
          type="button"
          aria-label="清空文件搜索"
          title="清空搜索"
          @click="searchQuery = ''"
        >
          <X :size="11" aria-hidden="true" />
        </button>
      </label>
      <button
        type="button"
        class="filter-tool"
        :aria-label="allFoldersExpanded ? '折叠全部' : '展开全部'"
        :title="allFoldersExpanded ? '折叠全部' : '展开全部'"
        :disabled="busy || !visibleFolderPaths.length"
        @click="toggleExpandAll"
      >
        <ChevronsDownUp v-if="allFoldersExpanded" :size="13" aria-hidden="true" />
        <ChevronsUpDown v-else :size="13" aria-hidden="true" />
      </button>
      <button
        type="button"
        class="filter-tool"
        :class="{ active: sortMode === 'name' }"
        :aria-label="sortMode === 'folders' ? '切换为按名称排序' : '切换为文件夹优先'"
        :title="sortMode === 'folders' ? '文件夹优先' : '按名称排序'"
        @click="toggleSortMode"
      >
        <ArrowDownAZ :size="13" aria-hidden="true" />
      </button>
      <button
        type="button"
        class="filter-tool"
        :class="{ active: !showUnsupported }"
        :aria-label="showUnsupported ? '隐藏不支持的文件' : '显示全部文件'"
        :title="showUnsupported ? '隐藏不支持的文件' : '显示全部文件'"
        @click="toggleUnsupported"
      >
        <EyeOff v-if="showUnsupported" :size="13" aria-hidden="true" />
        <Eye v-else :size="13" aria-hidden="true" />
      </button>
      <button
        type="button"
        class="filter-tool"
        aria-label="粘贴"
        title="粘贴"
        :disabled="busy || !clipboard"
        @click="pasteClipboard()"
      >
        <ClipboardPaste :size="13" aria-hidden="true" />
      </button>
    </div>

    <form v-if="entryMode" class="entry-form" @submit.prevent="submitEntry">
      <div class="entry-input-row">
        <input
          ref="entryInput"
          v-model="entryDraft"
          type="text"
          spellcheck="false"
          autocomplete="off"
          :placeholder="
            entryMode === 'rename'
              ? '输入新路径'
              : entryMode === 'create-folder'
                ? '例如 sections/results'
                : '例如 sections/results.tex'
          "
          @input="entryError = ''"
          @keydown.esc.prevent="cancelEntry"
        />
        <button type="submit" aria-label="确认" title="确认" :disabled="busy">
          <Check :size="13" aria-hidden="true" />
        </button>
        <button type="button" aria-label="取消" title="取消" @click="cancelEntry">
          <X :size="13" aria-hidden="true" />
        </button>
      </div>
      <p v-if="entryError" class="entry-error" role="alert">{{ entryError }}</p>
    </form>

    <div v-if="clipboard" class="clipboard-bar">
      <Copy v-if="clipboard.mode === 'copy'" :size="12" aria-hidden="true" />
      <Scissors v-else :size="12" aria-hidden="true" />
      <span>
        {{ clipboard.mode === "copy" ? "已复制" : "已剪切" }}
        {{ clipboard.paths.length }} 项
      </span>
      <button
        type="button"
        aria-label="取消剪贴板"
        title="取消"
        @click="clipboard = null"
      >
        <X :size="11" aria-hidden="true" />
      </button>
    </div>

    <div
      class="tree-scroll"
      :class="{ 'root-drop-active': directoryDropActive }"
      @click.self="clearSelection"
    >
      <LatexTreeNode
        v-for="node in filteredNodes"
        :key="node.path"
        :node="node"
        :selected-paths="selectedPaths"
        :expanded-paths="expandedPaths"
        :main-file="mainFile"
        :depth="0"
        :search-active="searchActive"
        :drop-active="dropTargetPath === node.path"
        @select="handleSelect"
        @context="openContextMenu"
        @drag-start="handleDragStart"
      />
      <p v-if="!filteredNodes.length" class="tree-empty">
        {{ searchActive ? "没有匹配的文件" : "项目中还没有文件" }}
      </p>
    </div>

    <div
      v-if="contextMenu && menuNode"
      class="tree-context-menu"
      role="menu"
      :style="{ left: `${contextMenu.x}px`, top: `${contextMenu.y}px` }"
      @pointerdown.stop
    >
      <button
        v-if="menuNode.kind === 'file'"
        type="button"
        role="menuitem"
        :disabled="!isSupportedFile(menuNode.path)"
        @click="emit('open', menuNode); closeContextMenu()"
      >
        打开
      </button>
      <button
        type="button"
        role="menuitem"
        :disabled="!canModifySingle"
        @click="startRename(menuNode.path); closeContextMenu()"
      >
        <Pencil :size="13" aria-hidden="true" />
        重命名
      </button>
      <button
        type="button"
        role="menuitem"
        :disabled="!canUseClipboard"
        @click="copySelection('copy')"
      >
        <Copy :size="13" aria-hidden="true" />
        复制
      </button>
      <button
        type="button"
        role="menuitem"
        :disabled="!canUseClipboard"
        @click="copySelection('cut')"
      >
        <Scissors :size="13" aria-hidden="true" />
        剪切
      </button>
      <button
        type="button"
        role="menuitem"
        :disabled="!clipboard || busy"
        @click="pasteClipboard(menuNode.kind === 'folder' ? menuNode.path : parentDirectory(menuNode.path))"
      >
        <ClipboardPaste :size="13" aria-hidden="true" />
        粘贴到此处
      </button>
      <span class="menu-divider" role="separator"></span>
      <button
        type="button"
        role="menuitem"
        class="danger"
        :disabled="!canDelete"
        @click="deleteSelection()"
      >
        <Trash2 :size="13" aria-hidden="true" />
        删除
      </button>
    </div>
  </aside>
</template>

<style scoped>
.latex-file-tree {
  display: grid;
  grid-template-rows: 38px 36px auto auto minmax(0, 1fr);
  min-width: 0;
  min-height: 0;
  outline: 0;
  overflow: hidden;
  border-right: 1px solid var(--app-border);
  background: var(--surface);
}

.latex-file-tree:focus-visible {
  box-shadow: inset 0 0 0 1px #526eb8;
}

.tree-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 5px;
  padding: 0 5px 0 11px;
  border-bottom: 1px solid var(--app-border);
}

.tree-header strong {
  overflow: hidden;
  color: var(--text-muted);
  font-size: 10px;
  font-weight: 650;
  text-overflow: ellipsis;
  text-transform: uppercase;
  white-space: nowrap;
}

.tree-tools {
  display: flex;
  gap: 1px;
}

.tree-tool {
  width: 25px;
  height: 25px;
  padding: 0;
  border: 0;
  border-radius: 5px;
  background: transparent;
  color: var(--text-subtle);
  box-shadow: none;
}

.tree-tool:hover:not(:disabled) {
  background: var(--surface-hover);
  color: var(--text);
}

.tree-tool:disabled {
  opacity: 0.22;
}

.tree-filter-row {
  display: flex;
  align-items: center;
  gap: 3px;
  padding: 5px 5px 4px;
  border-bottom: 1px solid var(--app-border);
}

.tree-search {
  display: flex;
  align-items: center;
  gap: 4px;
  flex: 1;
  min-width: 0;
  height: 26px;
  padding: 0 5px;
  border: 1px solid var(--app-border);
  border-radius: 5px;
  background: var(--surface);
  color: var(--text-subtle);
}

.tree-search:focus-within {
  border-color: var(--focus);
}

.tree-search input {
  flex: 1;
  min-width: 0;
  border: 0;
  outline: 0;
  background: transparent;
  color: var(--text);
  font-size: 11px;
}

.tree-search button,
.clipboard-bar button {
  display: grid;
  width: 18px;
  height: 18px;
  padding: 0;
  place-items: center;
  border: 0;
  border-radius: 4px;
  background: transparent;
  color: var(--text-subtle);
  cursor: pointer;
}

.tree-search button:hover,
.clipboard-bar button:hover {
  background: var(--surface-hover);
  color: var(--text);
}

.filter-tool {
  display: grid;
  width: 24px;
  height: 24px;
  flex: none;
  padding: 0;
  place-items: center;
  border: 0;
  border-radius: 5px;
  background: transparent;
  color: var(--text-subtle);
  cursor: pointer;
}

.filter-tool:hover:not(:disabled) {
  background: var(--surface-hover);
  color: var(--text);
}

.filter-tool.active {
  background: var(--tint);
  color: var(--focus);
}

.filter-tool:disabled {
  opacity: 0.28;
  cursor: not-allowed;
}

.entry-form {
  padding: 6px;
  border-bottom: 1px solid var(--app-border);
  background: var(--surface);
}

.entry-input-row {
  display: grid;
  grid-template-columns: minmax(0, 1fr) 25px 25px;
  gap: 3px;
}

.entry-input-row input {
  min-width: 0;
  height: 27px;
  padding: 0 7px;
  border: 1px solid var(--focus);
  border-radius: 6px;
  outline: 0;
  background: var(--surface);
  color: var(--text);
  font-size: 11px;
}

.entry-input-row button {
  display: grid;
  width: 25px;
  height: 27px;
  padding: 0;
  place-items: center;
  border: 0;
  border-radius: 5px;
  background: var(--surface-hover);
  color: var(--text-muted);
  cursor: pointer;
}

.entry-input-row button:hover {
  background: var(--surface-hover);
  color: var(--text);
}

.entry-error {
  margin: 5px 2px 0;
  color: var(--latex-error);
  font-size: 10px;
  line-height: 1.35;
}

.clipboard-bar {
  display: flex;
  align-items: center;
  gap: 5px;
  min-width: 0;
  height: 27px;
  padding: 0 6px 0 9px;
  border-bottom: 1px solid var(--app-border);
  background: var(--tint);
  color: var(--focus);
  font-size: 10px;
}

.clipboard-bar span {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.tree-scroll {
  min-height: 0;
  overflow: auto;
  padding: 5px 0 14px;
  transition: box-shadow 120ms ease;
}

.tree-scroll.root-drop-active {
  box-shadow: inset 0 0 0 1px #6078bf;
}

.tree-empty {
  margin: 16px 12px;
  color: var(--text-subtle);
  font-size: 11px;
  text-align: center;
}

.tree-context-menu {
  position: fixed;
  z-index: 1000;
  display: grid;
  width: 178px;
  padding: 5px;
  border: 1px solid var(--app-border-strong);
  border-radius: 8px;
  background: var(--surface-strong);
  box-shadow: 0 12px 34px rgb(0 0 0 / 44%);
}

.tree-context-menu button {
  display: flex;
  align-items: center;
  gap: 8px;
  min-height: 29px;
  padding: 0 8px;
  border: 0;
  border-radius: 5px;
  background: transparent;
  color: var(--text-muted);
  cursor: pointer;
  font-size: 12px;
  text-align: left;
}

.tree-context-menu button:hover:not(:disabled) {
  background: var(--surface-hover);
  color: var(--text);
}

.tree-context-menu button.danger {
  color: var(--latex-error);
}

.tree-context-menu button:disabled {
  opacity: 0.35;
  cursor: not-allowed;
}

.menu-divider {
  display: block;
  height: 1px;
  margin: 4px 3px;
  background: var(--surface-hover);
}

@media (prefers-reduced-motion: reduce) {
  .tree-scroll {
    transition: none;
  }
}
</style>
