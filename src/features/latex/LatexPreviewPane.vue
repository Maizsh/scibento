<script setup lang="ts">
import {
  computed,
  nextTick,
  onBeforeUnmount,
  onMounted,
  ref,
  shallowRef,
  watch,
} from "vue";
import { invoke } from "@tauri-apps/api/core";
import type { PDFDocumentLoadingTask, PDFDocumentProxy } from "pdfjs-dist";
import {
  Check,
  ChevronLeft,
  ChevronRight,
  CircleAlert,
  FileText,
  LoaderCircle,
  PencilLine,
  X,
  ZoomIn,
  ZoomOut,
} from "lucide-vue-next";
import PdfViewer from "../paper-reader/PdfViewer.vue";
import { loadPdfDocument } from "../paper-reader/pdfExtraction";
import type { PaperPage, PaperSelection } from "../paper-reader/types";
import type { LatexEditProposal, LatexReverseSync } from "./types";

type CodexPermissionMode =
  | "default"
  | "read-only"
  | "workspace"
  | "danger-full-access";

const props = withDefaults(
  defineProps<{
    projectId: string | null;
    hasPreview: boolean;
    revision: number;
    building: boolean;
    permissionMode?: CodexPermissionMode;
    beforeEdit?: (path: string) => Promise<boolean>;
  }>(),
  {
    permissionMode: "default",
  },
);

const emit = defineEmits<{
  "locate-source": [location: LatexReverseSync];
  "apply-edit": [proposal: LatexEditProposal];
  "sync-error": [message: string];
  close: [];
}>();

const viewer = ref<InstanceType<typeof PdfViewer> | null>(null);
const stageElement = ref<HTMLDivElement | null>(null);
const pdfDocument = shallowRef<PDFDocumentProxy | null>(null);
const pages = ref<PaperPage[]>([]);
const loading = ref(false);
const error = ref("");
const currentPage = ref(1);
const scale = ref(1);
const fitMode = ref(true);
const syncMarker = ref<{ left: number; top: number } | null>(null);
const selection = ref<PaperSelection | null>(null);
const selectionLocation = ref<LatexReverseSync | null>(null);
const selectionRange = ref<{
  path: string;
  startLine: number;
  endLine: number;
} | null>(null);
const locatingSelection = ref(false);
const editPanelOpen = ref(false);
const editInstruction = ref("");
const editLoading = ref(false);
const editError = ref("");
const editProposal = ref<LatexEditProposal | null>(null);
let loadingTask: PDFDocumentLoadingTask | null = null;
let resizeObserver: ResizeObserver | null = null;
let loadToken = 0;
let syncMarkerTimer = 0;
let selectionToken = 0;

const pageCount = computed(() => pages.value.length);
const zoomPercent = computed(() => Math.round(scale.value * 100));
const selectionPopoverStyle = computed(() => {
  const current = selection.value;
  if (!current) {
    return {};
  }
  const width = 390;
  const rect = current.popupRect;
  const left = clamp(
    rect.left + rect.width / 2,
    width / 2 + 12,
    window.innerWidth - width / 2 - 12,
  );
  const height = editProposal.value ? 410 : editPanelOpen.value ? 330 : 180;
  let top = rect.bottom + 10;
  if (top + height > window.innerHeight - 12) {
    top = Math.max(12, rect.top - height - 10);
  }
  return {
    left: `${left}px`,
    top: `${top}px`,
  };
});

function clamp(value: number, min: number, max: number): number {
  return Math.min(max, Math.max(min, value));
}

function errorMessage(value: unknown): string {
  if (typeof value === "string") {
    return value;
  }
  if (
    typeof value === "object" &&
    value !== null &&
    "message" in value &&
    typeof value.message === "string"
  ) {
    return value.message;
  }
  return "PDF 预览加载失败";
}

function updateFitScale() {
  const stage = stageElement.value;
  const largestWidth = Math.max(1, ...pages.value.map((page) => page.width));
  if (!stage || !pages.value.length) {
    return;
  }
  const available = Math.max(300, stage.clientWidth - 64);
  scale.value = clamp(available / largestWidth, 0.55, 2.2);
}

function changeZoom(delta: number) {
  fitMode.value = false;
  scale.value = clamp(Number((scale.value + delta).toFixed(2)), 0.5, 3.5);
}

function fitWidth() {
  fitMode.value = true;
  updateFitScale();
}

function jumpToPage(pageNumber: number, smooth = true) {
  if (!pageCount.value) {
    return;
  }
  const next = clamp(Math.round(pageNumber), 1, pageCount.value);
  currentPage.value = next;
  if (props.projectId)
    localStorage.setItem("latex.page." + props.projectId, String(next));
  viewer.value?.scrollToPage(next, smooth);
}

async function jumpToSyncLocation(
  pageNumber: number,
  x: number,
  y: number,
): Promise<boolean> {
  if (!pdfDocument.value || !pageCount.value) {
    return false;
  }
  const page = clamp(Math.round(pageNumber), 1, pageCount.value);
  jumpToPage(page, false);
  await nextTick();
  await new Promise<void>((resolve) => {
    requestAnimationFrame(() => resolve());
  });
  const stage = stageElement.value;
  const root = stage?.querySelector<HTMLElement>(".pdf-scroll");
  const target = root?.querySelector<HTMLElement>(
    `[data-page-shell][data-page-number="${page}"]`,
  );
  if (!stage || !root || !target) {
    return false;
  }
  root.scrollTo({
    top: Math.max(
      0,
      target.offsetTop + y * scale.value - root.clientHeight * 0.34,
    ),
    behavior: "auto",
  });
  await nextTick();
  const stageRect = stage.getBoundingClientRect();
  const pageRect = target.getBoundingClientRect();
  syncMarker.value = {
    left: pageRect.left - stageRect.left + x * scale.value,
    top: pageRect.top - stageRect.top + y * scale.value,
  };
  if (syncMarkerTimer) {
    window.clearTimeout(syncMarkerTimer);
  }
  syncMarkerTimer = window.setTimeout(() => {
    syncMarker.value = null;
    syncMarkerTimer = 0;
  }, 1900);
  return true;
}

function handlePageInput(event: Event) {
  const value = Number((event.target as HTMLInputElement).value);
  if (Number.isFinite(value)) {
    jumpToPage(value, false);
  }
}

function handlePageVisible(pageNumber: number) {
  currentPage.value = pageNumber;
  if (props.projectId)
    localStorage.setItem("latex.page." + props.projectId, String(pageNumber));
}

function clearSelectionState() {
  selectionToken += 1;
  selection.value = null;
  selectionLocation.value = null;
  selectionRange.value = null;
  locatingSelection.value = false;
  editPanelOpen.value = false;
  editInstruction.value = "";
  editLoading.value = false;
  editError.value = "";
  editProposal.value = null;
}

function selectionPoint(
  rect: [number, number, number, number],
  page: PaperPage,
): { x: number; y: number } {
  return {
    x: ((rect[0] + rect[2]) / 2) * page.width,
    y: ((rect[1] + rect[3]) / 2) * page.height,
  };
}

async function reverseAt(
  page: number,
  point: { x: number; y: number },
): Promise<LatexReverseSync> {
  return invoke<LatexReverseSync>("reverse_sync_latex", {
    projectId: props.projectId,
    page,
    x: point.x,
    y: point.y,
  });
}

async function handleSelection(value: PaperSelection | null) {
  const token = ++selectionToken;
  selection.value = value;
  selectionLocation.value = null;
  selectionRange.value = null;
  locatingSelection.value = false;
  editPanelOpen.value = false;
  editInstruction.value = "";
  editLoading.value = false;
  editError.value = "";
  editProposal.value = null;
  if (!value || !props.projectId) {
    return;
  }
  const page = pages.value.find((item) => item.pageNo === value.page);
  if (!page || !value.rects.length) {
    return;
  }
  locatingSelection.value = true;
  try {
    const firstRect = value.rects[0];
    const lastRect = value.rects[value.rects.length - 1];
    const [start, end] = await Promise.all([
      reverseAt(value.page, selectionPoint(firstRect, page)),
      reverseAt(value.page, selectionPoint(lastRect, page)),
    ]);
    if (token !== selectionToken) {
      return;
    }
    selectionLocation.value = start;
    const sameFile = start.path === end.path;
    selectionRange.value = {
      path: start.path,
      startLine: sameFile ? Math.min(start.line, end.line) : start.line,
      endLine: sameFile ? Math.max(start.line, end.line) : start.line,
    };
  } catch {
    if (token === selectionToken) {
      selectionLocation.value = null;
      selectionRange.value = null;
    }
  } finally {
    if (token === selectionToken) {
      locatingSelection.value = false;
    }
  }
}

function locateSelectionSource() {
  if (selectionLocation.value) {
    emit("locate-source", selectionLocation.value);
  }
}

function openEditPanel() {
  if (!selectionRange.value || !selection.value) {
    return;
  }
  editPanelOpen.value = true;
  editError.value = "";
}

async function proposeEdit() {
  const currentSelection = selection.value;
  const range = selectionRange.value;
  if (!currentSelection || !range || !props.projectId || editLoading.value) {
    return;
  }
  if (props.beforeEdit && !(await props.beforeEdit(range.path))) {
    return;
  }
  editLoading.value = true;
  editError.value = "";
  editProposal.value = null;
  try {
    editProposal.value = await invoke<LatexEditProposal>("propose_latex_edit", {
      request: {
        projectId: props.projectId,
        path: range.path,
        startLine: range.startLine,
        endLine: range.endLine,
        selectedText: currentSelection.text,
        instruction: editInstruction.value,
        permissionMode: props.permissionMode,
      },
    });
    editPanelOpen.value = false;
  } catch (value) {
    editError.value = errorMessage(value);
  } finally {
    editLoading.value = false;
  }
}

function rejectProposal() {
  editProposal.value = null;
  editPanelOpen.value = true;
  editError.value = "";
}

function applyProposal() {
  const proposal = editProposal.value;
  if (!proposal) {
    return;
  }
  emit("apply-edit", {
    ...proposal,
    replacement: proposal.replacement,
  });
  clearSelectionState();
}

async function handleSyncClick(position: {
  page: number;
  x: number;
  y: number;
}) {
  if (!props.projectId) {
    return;
  }
  clearSelectionState();
  try {
    const location = await invoke<LatexReverseSync>("reverse_sync_latex", {
      projectId: props.projectId,
      page: position.page,
      x: position.x,
      y: position.y,
    });
    emit("locate-source", location);
  } catch (value) {
    emit("sync-error", errorMessage(value));
  }
}

async function destroyCurrentPdf() {
  if (loadingTask) {
    const task = loadingTask;
    loadingTask = null;
    await task.destroy().catch(() => undefined);
  }
  pdfDocument.value = null;
  pages.value = [];
}

async function loadPdf() {
  const token = ++loadToken;
  await destroyCurrentPdf();
  if (token !== loadToken) return;
  clearSelectionState();
  error.value = "";
  currentPage.value = 1;
  fitMode.value = true;
  if (!props.projectId || !props.hasPreview) {
    loading.value = false;
    return;
  }
  loading.value = true;
  try {
    const bytes = await invoke<number[]>("read_latex_preview", {
      projectId: props.projectId,
    });
    if (token !== loadToken) {
      return;
    }
    const task = loadPdfDocument(new Uint8Array(bytes));
    loadingTask = task;
    const pdf = await task.promise;
    if (token !== loadToken) {
      return;
    }
    const loadedPages: PaperPage[] = [];
    for (let pageNo = 1; pageNo <= pdf.numPages; pageNo += 1) {
      const page = await pdf.getPage(pageNo);
      const viewport = page.getViewport({ scale: 1 });
      loadedPages.push({
        pageNo,
        width: viewport.width,
        height: viewport.height,
        text: "",
      });
    }
    if (token !== loadToken) {
      return;
    }
    pdfDocument.value = pdf;
    const page =
      Number(localStorage.getItem("latex.page." + props.projectId)) || 1;
    pages.value = loadedPages;
    await nextTick();
    updateFitScale();
    await nextTick();
    if (token === loadToken) jumpToPage(page, false);
  } catch (loadError) {
    if (token === loadToken) {
      error.value = errorMessage(loadError);
      pdfDocument.value = null;
      pages.value = [];
    }
  } finally {
    if (token === loadToken) {
      loading.value = false;
    }
  }
}

watch(
  () => [props.projectId, props.hasPreview, props.revision] as const,
  () => {
    void loadPdf();
  },
);

onMounted(() => {
  if (stageElement.value) {
    resizeObserver = new ResizeObserver(() => {
      if (fitMode.value) {
        updateFitScale();
      }
    });
    resizeObserver.observe(stageElement.value);
  }
  void loadPdf();
});

onBeforeUnmount(() => {
  loadToken += 1;
  if (syncMarkerTimer) {
    window.clearTimeout(syncMarkerTimer);
  }
  resizeObserver?.disconnect();
  void destroyCurrentPdf();
});

defineExpose({ jumpToPage, jumpToSyncLocation });
</script>

<template>
  <section class="latex-preview-pane" aria-label="LaTeX 编译预览">
    <header class="preview-toolbar">
      <div class="preview-document">
        <slot name="drag-handle" />
      </div>

      <div v-if="pdfDocument" class="preview-controls">
        <button
          type="button"
          aria-label="上一页"
          title="上一页"
          :disabled="currentPage <= 1"
          @click="jumpToPage(currentPage - 1)"
        >
          <ChevronLeft :size="17" />
        </button>
        <label class="preview-page-input">
          <span class="sr-only">当前页码</span>
          <input
            type="number"
            min="1"
            :max="pageCount"
            :value="currentPage"
            @change="handlePageInput"
          />
          <span>/ {{ pageCount }}</span>
        </label>
        <button
          type="button"
          aria-label="下一页"
          title="下一页"
          :disabled="currentPage >= pageCount"
          @click="jumpToPage(currentPage + 1)"
        >
          <ChevronRight :size="17" />
        </button>
        <span class="preview-divider"></span>
        <button
          type="button"
          aria-label="缩小"
          title="缩小"
          @click="changeZoom(-0.1)"
        >
          <ZoomOut :size="17" />
        </button>
        <button
          class="preview-zoom-value"
          type="button"
          title="适应宽度"
          @click="fitWidth"
        >
          {{ zoomPercent }}%
        </button>
        <button
          type="button"
          aria-label="放大"
          title="放大"
          @click="changeZoom(0.1)"
        >
          <ZoomIn :size="17" />
        </button>
      </div>

      <span v-if="building" class="preview-building" role="status">
        <LoaderCircle :size="14" class="spin" aria-hidden="true" />
        编译中
      </span>
      <button
        type="button"
        class="preview-pane-close"
        aria-label="关闭编译预览"
        title="关闭编译预览"
        @click="emit('close')"
      >
        <X :size="15" aria-hidden="true" />
      </button>
    </header>

    <div ref="stageElement" class="preview-stage">
      <div v-if="loading" class="preview-state">
        <LoaderCircle :size="26" class="spin" aria-hidden="true" />
        <strong>正在加载 PDF</strong>
      </div>

      <div v-else-if="error" class="preview-state error" role="alert">
        <CircleAlert :size="28" aria-hidden="true" />
        <strong>预览加载失败</strong>
        <span>{{ error }}</span>
      </div>

      <div v-else-if="!pdfDocument" class="preview-state">
        <div class="preview-empty-icon">
          <FileText :size="29" aria-hidden="true" />
        </div>
        <strong>编译后在这里预览 PDF</strong>
      </div>

      <PdfViewer
        v-else
        ref="viewer"
        :pdf-document="pdfDocument"
        :pages="pages"
        :scale="scale"
        :highlights="[]"
        @selected="handleSelection"
        @sync-click="handleSyncClick"
        @page-visible="handlePageVisible"
      />
      <div
        v-if="syncMarker"
        class="sync-marker"
        :style="{ left: `${syncMarker.left}px`, top: `${syncMarker.top}px` }"
        aria-hidden="true"
      ></div>
    </div>

    <div
      v-if="selection"
      class="preview-selection-popover"
      :style="selectionPopoverStyle"
      role="dialog"
      aria-label="PDF 选区操作"
      @pointerdown.stop
      @dblclick.stop
    >
      <header class="selection-popover-header">
        <span>PDF 选区</span>
        <button
          type="button"
          aria-label="关闭选区操作"
          title="关闭"
          @click="clearSelectionState"
        >
          <X :size="14" aria-hidden="true" />
        </button>
      </header>
      <blockquote>{{ selection.text }}</blockquote>

      <div v-if="locatingSelection" class="selection-locating">
        <LoaderCircle :size="13" class="spin" aria-hidden="true" />
        正在定位源码
      </div>
      <div v-else-if="selectionLocation" class="selection-location">
        <span :title="selectionLocation.path">
          {{ selectionLocation.path }}:{{
            selectionRange?.startLine ?? selectionLocation.line
          }}
          <template
            v-if="
              selectionRange &&
              selectionRange.endLine > selectionRange.startLine
            "
          >
            - {{ selectionRange.endLine }}
          </template>
        </span>
        <button type="button" @click="locateSelectionSource">查看源码</button>
      </div>
      <p v-else class="selection-unmapped">
        该位置没有可用的 SyncTeX 源码映射，请先重新编译。
      </p>

      <p v-if="editError" class="selection-edit-error" role="alert">
        {{ editError }}
      </p>

      <template v-if="editProposal">
        <div class="selection-proposal-heading">
          <PencilLine :size="14" aria-hidden="true" />
          <span>修改内容</span>
        </div>
        <textarea
          v-model="editProposal.replacement"
          class="selection-proposal-content"
          rows="7"
          spellcheck="false"
          aria-label="修改后的内容"
        ></textarea>
        <div class="selection-popover-actions">
          <button type="button" @click="rejectProposal">返回</button>
          <button
            type="button"
            class="primary"
            :disabled="!editProposal.replacement.trim()"
            @click="applyProposal"
          >
            <Check :size="14" aria-hidden="true" />
            应用修改
          </button>
        </div>
      </template>

      <template v-else-if="editPanelOpen && selectionRange">
        <label class="selection-instruction">
          <span>修改要求</span>
          <textarea
            v-model="editInstruction"
            rows="3"
            placeholder="例如：改得更简洁、更正式，保留引用和公式"
          ></textarea>
        </label>
        <div class="selection-popover-actions">
          <button
            type="button"
            :disabled="editLoading"
            @click="editPanelOpen = false"
          >
            取消
          </button>
          <button
            type="button"
            class="primary"
            :disabled="editLoading"
            @click="proposeEdit"
          >
            <LoaderCircle
              v-if="editLoading"
              :size="14"
              class="spin"
              aria-hidden="true"
            />
            <PencilLine v-else :size="14" aria-hidden="true" />
            {{ editLoading ? "正在生成" : "生成修改" }}
          </button>
        </div>
      </template>

      <div v-else class="selection-popover-actions">
        <button
          type="button"
          :disabled="!selectionRange"
          @click="openEditPanel"
        >
          <PencilLine :size="14" aria-hidden="true" />
          提出修改
        </button>
      </div>
    </div>
  </section>
</template>

<style scoped>
.latex-preview-pane {
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  grid-template-rows: 46px minmax(0, 1fr);
  width: 100%;
  max-width: 100%;
  min-width: 0;
  min-height: 0;
  overflow: hidden;
  background: var(--surface-strong);
  container-type: inline-size;
}

.preview-toolbar {
  position: relative;
  z-index: 8;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  min-width: 0;
  padding: 0 9px 0 8px;
  border-bottom: 1px solid var(--app-border);
  background: var(--surface);
}

.preview-pane-close {
  display: grid;
  width: 28px;
  height: 28px;
  flex: none;
  padding: 0;
  place-items: center;
  border: 0;
  border-radius: 6px;
  background: transparent;
  color: var(--text-subtle);
  cursor: pointer;
}

.preview-pane-close:hover {
  background: var(--surface-hover);
  color: var(--text);
}

.preview-document {
  display: flex;
  align-items: center;
  gap: 8px;
  min-width: 0;
  color: var(--focus);
}

.preview-document > div {
  display: flex;
  flex-direction: column;
  min-width: 0;
}

.preview-document strong {
  color: var(--text);
  font-size: 12px;
  font-weight: 630;
}

.preview-document span {
  margin-top: 1px;
  overflow: hidden;
  color: var(--text-subtle);
  font-size: 10px;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.preview-controls {
  display: flex;
  flex: none;
  align-items: center;
  gap: 2px;
}

.preview-controls button,
.preview-controls input {
  font: inherit;
}

.preview-controls > button,
.preview-page-input {
  min-height: 30px;
}

.preview-controls > button {
  display: grid;
  width: 30px;
  height: 30px;
  padding: 0;
  place-items: center;
  border: 0;
  border-radius: 6px;
  background: transparent;
  color: var(--text-muted);
  cursor: pointer;
}

.preview-controls > button:hover:not(:disabled) {
  background: var(--surface-hover);
  color: var(--text);
}

.preview-controls > button:disabled {
  opacity: 0.3;
}

.preview-page-input {
  display: flex;
  align-items: center;
  gap: 4px;
  color: var(--text-subtle);
  font-size: 11px;
}

.preview-page-input input {
  width: 36px;
  height: 28px;
  padding: 0;
  border: 1px solid var(--app-border-strong);
  border-radius: 5px;
  outline: 0;
  background: var(--surface-hover);
  color: var(--text);
  font-size: 11px;
  text-align: center;
  appearance: textfield;
}

.preview-page-input input::-webkit-inner-spin-button,
.preview-page-input input::-webkit-outer-spin-button {
  appearance: none;
}

.preview-zoom-value {
  min-width: 42px;
  padding: 0 4px;
  font-size: 10px;
  font-variant-numeric: tabular-nums;
}

.preview-divider {
  width: 1px;
  height: 18px;
  margin: 0 3px;
  background: var(--surface-hover);
}

.preview-building {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  flex: none;
  padding: 3px 7px;
  border: 1px solid var(--focus);
  border-radius: 7px;
  background: var(--tint);
  color: var(--focus);
  font-size: 10px;
}

.preview-stage {
  position: relative;
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  min-width: 0;
  min-height: 0;
  overflow: hidden;
}

.preview-stage > :deep(.pdf-scroll) {
  background: var(--surface-strong);
  grid-area: 1 / 1;
}

.sync-marker {
  position: absolute;
  z-index: 20;
  width: 18px;
  height: 18px;
  border: 1.5px solid var(--focus);
  border-radius: 50%;
  background: rgb(68 107 228 / 26%);
  box-shadow:
    0 0 0 4px rgb(68 107 228 / 18%),
    0 0 18px rgb(104 136 245 / 65%);
  pointer-events: none;
  transform: translate(-50%, -50%);
  animation: sync-pulse 700ms ease-out 2;
}

.preview-selection-popover {
  position: fixed;
  z-index: 1000;
  display: grid;
  gap: 9px;
  width: 390px;
  max-height: min(78vh, 560px);
  padding: 11px;
  overflow: auto;
  border: 1px solid var(--app-border-strong);
  border-radius: 10px;
  background: var(--surface-strong);
  color: var(--text);
  box-shadow: 0 18px 48px rgb(0 0 0 / 48%);
  transform: translateX(-50%);
}

.selection-popover-header,
.selection-location,
.selection-popover-actions,
.selection-proposal-heading {
  display: flex;
  align-items: center;
  gap: 8px;
}

.selection-popover-header {
  justify-content: space-between;
  color: var(--focus);
  font-size: 11px;
  font-weight: 650;
  text-transform: uppercase;
}

.selection-popover-header button {
  display: grid;
  width: 24px;
  height: 24px;
  padding: 0;
  place-items: center;
  border: 0;
  border-radius: 5px;
  background: transparent;
  color: var(--text-subtle);
  cursor: pointer;
}

.selection-popover-header button:hover {
  background: var(--surface-hover);
  color: var(--text);
}

.preview-selection-popover blockquote {
  max-height: 90px;
  margin: 0;
  padding: 7px 8px;
  overflow: auto;
  border-left: 2px solid var(--focus);
  background: var(--surface);
  color: var(--focus);
  font-size: 11px;
  line-height: 1.5;
}

.selection-locating,
.selection-unmapped {
  display: flex;
  align-items: center;
  gap: 6px;
  margin: 0;
  color: var(--text-subtle);
  font-size: 10px;
}

.selection-location {
  min-width: 0;
  font-size: 10px;
}

.selection-location span {
  flex: 1;
  overflow: hidden;
  color: var(--focus);
  font-family: "JetBrains Mono", "Cascadia Code", Consolas, monospace;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.selection-location button,
.selection-popover-actions button {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 5px;
  min-height: 29px;
  padding: 0 9px;
  border: 1px solid var(--app-border-strong);
  border-radius: 6px;
  background: var(--surface-hover);
  color: var(--text-muted);
  cursor: pointer;
  font-size: 11px;
  white-space: nowrap;
}

.selection-location button:hover,
.selection-popover-actions button:hover:not(:disabled) {
  background: var(--surface-hover);
  color: var(--text);
}

.selection-popover-actions {
  justify-content: flex-end;
}

.selection-popover-actions button.primary {
  border-color: var(--focus);
  background: var(--brand);
  color: #fff;
}

.selection-popover-actions button:disabled {
  opacity: 0.4;
  cursor: not-allowed;
}

.selection-instruction {
  display: grid;
  gap: 5px;
  color: var(--text-subtle);
  font-size: 10px;
}

.selection-instruction textarea,
.selection-proposal-content {
  width: 100%;
  min-width: 0;
  resize: vertical;
  border: 1px solid var(--app-border-strong);
  border-radius: 7px;
  outline: 0;
  background: var(--bg);
  color: var(--text);
  font-size: 11px;
  line-height: 1.55;
}

.selection-instruction textarea {
  padding: 7px 8px;
}

.selection-proposal-content {
  min-height: 132px;
  padding: 8px;
  font-family: "JetBrains Mono", "Cascadia Code", Consolas, monospace;
}

.selection-instruction textarea:focus,
.selection-proposal-content:focus {
  border-color: var(--focus);
  box-shadow: 0 0 0 2px rgb(86 111 180 / 16%);
}

.selection-proposal-heading {
  color: var(--focus);
  font-size: 11px;
  font-weight: 600;
}

.selection-edit-error {
  margin: 0;
  padding: 6px 8px;
  border: 1px solid var(--app-border-strong);
  border-radius: 6px;
  background: var(--latex-error-bg);
  color: var(--latex-error);
  font-size: 10px;
  line-height: 1.45;
}

.preview-state {
  display: flex;
  align-items: center;
  justify-content: center;
  flex-direction: column;
  gap: 9px;
  min-width: 0;
  padding: 24px;
  color: var(--text-subtle);
  text-align: center;
}

.preview-state strong {
  color: var(--text-muted);
  font-size: 14px;
  font-weight: 600;
}

.preview-state span {
  color: var(--text-subtle);
  font-size: 11px;
}

.preview-state.error {
  color: var(--latex-error);
}

.preview-state.error strong {
  color: var(--latex-error);
}

.preview-empty-icon {
  display: grid;
  width: 60px;
  height: 60px;
  margin-bottom: 4px;
  place-items: center;
  border: 1px solid var(--app-border-strong);
  border-radius: 16px;
  background: var(--surface-strong);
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

@keyframes sync-pulse {
  0% {
    opacity: 1;
    transform: translate(-50%, -50%) scale(0.7);
  }
  100% {
    opacity: 0.45;
    transform: translate(-50%, -50%) scale(1.7);
  }
}

@container (max-width: 640px) {
  .preview-document > div {
    display: none;
  }

  .preview-divider,
  .preview-zoom-value {
    display: none;
  }

  .preview-toolbar {
    gap: 4px;
    padding: 0 5px;
  }
}

@container (max-width: 470px) {
  .preview-building {
    display: none;
  }

  .preview-controls > button:nth-of-type(1),
  .preview-controls > button:nth-of-type(2),
  .preview-controls > button:nth-of-type(4),
  .preview-controls > button:nth-of-type(6) {
    display: none;
  }
}

@media (prefers-reduced-motion: reduce) {
  .spin {
    animation-duration: 0.01ms !important;
  }
}
</style>
