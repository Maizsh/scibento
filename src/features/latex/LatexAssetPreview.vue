<script setup lang="ts">
import {
  computed,
  nextTick,
  onBeforeUnmount,
  ref,
  watch,
} from "vue";
import { invoke } from "@tauri-apps/api/core";
import type { PDFDocumentLoadingTask } from "pdfjs-dist";
import {
  Check,
  Copy,
  FileImage,
  FileText,
  ImageOff,
  ImagePlus,
  LoaderCircle,
} from "lucide-vue-next";
import { loadPdfDocument } from "@/features/paper-reader/pdfExtraction";
import { fileExtension } from "./fileTree";
import {
  buildLatexImageSnippet,
  imageLabelFromPath,
} from "./imageInsert";
import type { LatexImageInsertOptions } from "./types";

const props = defineProps<{
  projectId: string;
  path: string;
}>();

const emit = defineEmits<{
  "insert-image": [options: LatexImageInsertOptions];
}>();

const loading = ref(false);
const error = ref("");
const imageUrl = ref("");
const pdfHost = ref<HTMLDivElement | null>(null);
const pageCount = ref(0);
const imageWidth = ref(0);
const imageHeight = ref(0);
const byteSize = ref(0);
const usageCount = ref<number | null>(null);
const insertWidth = ref(85);
const insertMode = ref<"centered" | "full">("centered");
const caption = ref("");
const label = ref("");
const copiedCode = ref(false);
let generation = 0;
let loadingTask: PDFDocumentLoadingTask | null = null;
let copyTimer = 0;

const extension = computed(() => fileExtension(props.path));
const kindLabel = computed(() =>
  extension.value === "pdf"
    ? "PDF 资源"
    : extension.value === "eps"
      ? "EPS 矢量资源"
      : "图片资源",
);
const canInsert = computed(() => extension.value !== "eps");
const imageMetrics = computed(() => {
  const parts: string[] = [];
  if (imageWidth.value && imageHeight.value) {
    parts.push(`${imageWidth.value} × ${imageHeight.value}`);
  }
  if (pageCount.value) {
    parts.push(`${pageCount.value} 页`);
  }
  if (byteSize.value) {
    parts.push(formatBytes(byteSize.value));
  }
  if (usageCount.value !== null) {
    parts.push(`引用 ${usageCount.value} 次`);
  }
  return parts.join(" · ");
});
const snippet = computed(() =>
  buildLatexImageSnippet({
    path: props.path,
    width: insertWidth.value,
    mode: insertMode.value,
    caption: caption.value,
    label: label.value,
  }).code,
);

function formatBytes(value: number): string {
  if (value < 1024) {
    return `${value} B`;
  }
  if (value < 1024 * 1024) {
    return `${(value / 1024).toFixed(1)} KB`;
  }
  return `${(value / (1024 * 1024)).toFixed(2)} MB`;
}

function resetInsertPanel() {
  insertWidth.value = 85;
  insertMode.value = "centered";
  caption.value = "";
  label.value = imageLabelFromPath(props.path);
  copiedCode.value = false;
  imageWidth.value = 0;
  imageHeight.value = 0;
  byteSize.value = 0;
  usageCount.value = null;
}

function handleImageLoad(event: Event) {
  const image = event.target as HTMLImageElement;
  imageWidth.value = image.naturalWidth;
  imageHeight.value = image.naturalHeight;
}

async function copySnippet() {
  try {
    await navigator.clipboard.writeText(snippet.value);
    copiedCode.value = true;
    if (copyTimer) {
      window.clearTimeout(copyTimer);
    }
    copyTimer = window.setTimeout(() => {
      copiedCode.value = false;
      copyTimer = 0;
    }, 1400);
  } catch (value) {
    error.value = errorMessage(value);
  }
}

function insertImage() {
  emit("insert-image", {
    path: props.path,
    width: insertWidth.value,
    mode: insertMode.value,
    caption: caption.value,
    label: label.value,
  });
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
  return "资源预览加载失败";
}

function cleanup() {
  if (imageUrl.value) {
    URL.revokeObjectURL(imageUrl.value);
    imageUrl.value = "";
  }
  if (loadingTask) {
    void loadingTask.destroy().catch(() => undefined);
    loadingTask = null;
  }
  if (pdfHost.value) {
    pdfHost.value.replaceChildren();
  }
}

async function renderPdf(bytes: Uint8Array, currentGeneration: number) {
  loadingTask = loadPdfDocument(bytes);
  const pdf = await loadingTask.promise;
  if (currentGeneration !== generation) {
    return;
  }
  pageCount.value = pdf.numPages;
  await nextTick();
  const host = pdfHost.value;
  if (!host) {
    return;
  }
  host.replaceChildren();
  const total = Math.min(pdf.numPages, 30);
  for (let pageNumber = 1; pageNumber <= total; pageNumber += 1) {
    if (currentGeneration !== generation) {
      return;
    }
    const page = await pdf.getPage(pageNumber);
    const viewport = page.getViewport({ scale: 1.5 });
    const shell = document.createElement("div");
    shell.className = "asset-pdf-page";
    const label = document.createElement("span");
    label.className = "asset-pdf-label";
    label.textContent = `第 ${pageNumber} 页`;
    const canvas = document.createElement("canvas");
    const pixelRatio = Math.min(window.devicePixelRatio || 1, 2);
    canvas.width = Math.floor(viewport.width * pixelRatio);
    canvas.height = Math.floor(viewport.height * pixelRatio);
    canvas.style.width = `${Math.floor(viewport.width)}px`;
    canvas.style.height = `${Math.floor(viewport.height)}px`;
    const context = canvas.getContext("2d");
    if (!context) {
      continue;
    }
    shell.append(label, canvas);
    host.append(shell);
    await page.render({
      canvas,
      canvasContext: context,
      viewport,
      transform: [pixelRatio, 0, 0, pixelRatio, 0, 0],
    }).promise;
  }
}

async function loadAsset() {
  const currentGeneration = ++generation;
  cleanup();
  loading.value = true;
  error.value = "";
  pageCount.value = 0;
  resetInsertPanel();
  try {
    void invoke<number>("get_latex_asset_usage", {
      projectId: props.projectId,
      path: props.path,
    })
      .then((count) => {
        if (currentGeneration === generation) {
          usageCount.value = count;
        }
      })
      .catch(() => undefined);
    const raw = await invoke<number[]>("read_latex_asset", {
      projectId: props.projectId,
      path: props.path,
    });
    if (currentGeneration !== generation) {
      return;
    }
    const bytes = new Uint8Array(raw);
    byteSize.value = bytes.length;
    if (extension.value === "pdf") {
      await renderPdf(bytes, currentGeneration);
    } else if (["png", "jpg", "jpeg"].includes(extension.value)) {
      const mime = extension.value === "png" ? "image/png" : "image/jpeg";
      imageUrl.value = URL.createObjectURL(
        new Blob([bytes], { type: mime }),
      );
    }
  } catch (value) {
    if (currentGeneration === generation) {
      error.value = errorMessage(value);
    }
  } finally {
    if (currentGeneration === generation) {
      loading.value = false;
    }
  }
}

watch(
  () => [props.projectId, props.path],
  () => void loadAsset(),
  { immediate: true },
);

onBeforeUnmount(() => {
  generation += 1;
  cleanup();
  if (copyTimer) {
    window.clearTimeout(copyTimer);
  }
});
</script>

<template>
  <section class="asset-preview" aria-label="LaTeX 资源预览">
    <header class="asset-preview-header">
      <span class="asset-kind">
        <FileImage v-if="extension !== 'pdf'" :size="15" aria-hidden="true" />
        <FileText v-else :size="15" aria-hidden="true" />
        {{ kindLabel }}
      </span>
      <span class="asset-path" :title="path">{{ path }}</span>
      <span v-if="imageMetrics" class="asset-metrics">
        {{ imageMetrics }}
      </span>
    </header>

    <section
      v-if="canInsert && !error"
      class="asset-insert-panel"
      aria-label="插入 LaTeX 图片"
    >
      <div class="insert-fields">
        <label>
          <span>宽度</span>
          <select v-model.number="insertWidth" :disabled="insertMode === 'full'">
            <option :value="25">25%</option>
            <option :value="50">50%</option>
            <option :value="75">75%</option>
            <option :value="85">85%</option>
            <option :value="100">100%</option>
          </select>
        </label>
        <label>
          <span>排版</span>
          <select v-model="insertMode">
            <option value="centered">居中浮动</option>
            <option value="full">通栏 figure*</option>
          </select>
        </label>
        <label class="caption-field">
          <span>图注</span>
          <input
            v-model="caption"
            type="text"
            placeholder="图片标题"
            maxlength="160"
          />
        </label>
        <label>
          <span>标签</span>
          <input
            v-model="label"
            type="text"
            placeholder="fig:example"
            maxlength="120"
            spellcheck="false"
          />
        </label>
      </div>
      <div class="insert-actions">
        <button type="button" title="复制 LaTeX 代码" @click="copySnippet">
          <Check v-if="copiedCode" :size="14" aria-hidden="true" />
          <Copy v-else :size="14" aria-hidden="true" />
          {{ copiedCode ? "已复制" : "复制代码" }}
        </button>
        <button type="button" class="primary" @click="insertImage">
          <ImagePlus :size="14" aria-hidden="true" />
          插入到编辑器
        </button>
      </div>
    </section>

    <div v-if="loading" class="asset-state" role="status">
      <LoaderCircle :size="22" class="spin" aria-hidden="true" />
      正在读取资源
    </div>
    <div v-else-if="error" class="asset-state error" role="alert">
      <ImageOff :size="23" aria-hidden="true" />
      <span>{{ error }}</span>
    </div>
    <div v-else-if="extension === 'eps'" class="asset-state">
      <ImageOff :size="24" aria-hidden="true" />
      <div>
        <strong>EPS 文件已保存在项目中</strong>
        <span>当前可直接预览和自动插入 PNG、JPG、PDF；EPS 请先转换为 PDF 或 PNG。</span>
      </div>
    </div>
    <div v-else-if="imageUrl" class="asset-image-stage">
      <img :src="imageUrl" :alt="path" @load="handleImageLoad" />
    </div>
    <div v-show="extension === 'pdf' && !loading && !error" ref="pdfHost" class="asset-pdf-stage"></div>
  </section>
</template>

<style scoped>
.asset-preview {
  display: flex;
  flex-direction: column;
  width: 100%;
  height: 100%;
  min-width: 0;
  min-height: 0;
  background: var(--bg);
  container-type: inline-size;
}

.asset-preview-header {
  display: flex;
  align-items: center;
  gap: 10px;
  flex: none;
  height: 38px;
  padding: 0 12px;
  border-bottom: 1px solid var(--app-border);
  background: var(--surface);
}

.asset-kind {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  flex: none;
  color: var(--focus);
  font-size: 11px;
  font-weight: 600;
}

.asset-path {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  color: var(--text-subtle);
  font-size: 11px;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.asset-metrics {
  flex: none;
  color: var(--text-subtle);
  font-size: 10px;
}

.asset-insert-panel {
  display: flex;
  align-items: flex-end;
  gap: 10px;
  flex: none;
  padding: 9px 12px 10px;
  border-bottom: 1px solid var(--app-border);
  background: var(--surface);
}

.insert-fields {
  display: grid;
  grid-template-columns: 78px 116px minmax(120px, 1fr) minmax(130px, 1fr);
  gap: 7px;
  flex: 1;
  min-width: 0;
}

.insert-fields label {
  display: grid;
  gap: 4px;
  min-width: 0;
}

.insert-fields label > span {
  color: var(--text-subtle);
  font-size: 9px;
  font-weight: 600;
}

.insert-fields input,
.insert-fields select {
  width: 100%;
  height: 28px;
  min-width: 0;
  padding: 0 7px;
  border: 1px solid var(--app-border-strong);
  border-radius: 6px;
  outline: 0;
  background: var(--bg);
  color: var(--text);
  font-size: 11px;
}

.insert-fields input:focus,
.insert-fields select:focus {
  border-color: var(--focus);
  box-shadow: 0 0 0 2px rgb(80 105 177 / 16%);
}

.insert-fields select:disabled {
  opacity: 0.45;
}

.insert-actions {
  display: flex;
  gap: 6px;
  flex: none;
}

.insert-actions button {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  height: 28px;
  padding: 0 9px;
  border: 1px solid var(--app-border-strong);
  border-radius: 6px;
  background: var(--surface-strong);
  color: var(--text-muted);
  cursor: pointer;
  font-size: 10px;
  white-space: nowrap;
}

.insert-actions button:hover {
  background: var(--surface-hover);
  color: var(--text);
}

.insert-actions button.primary {
  border-color: var(--focus);
  background: var(--brand);
  color: #fff;
}

.asset-state {
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 10px;
  flex: 1;
  padding: 24px;
  color: var(--text-subtle);
  font-size: 12px;
  text-align: center;
}

.asset-state.error {
  color: var(--latex-error);
}

.asset-state strong,
.asset-state span {
  display: block;
}

.asset-state strong {
  color: var(--text-muted);
  font-size: 13px;
}

.asset-state div span {
  margin-top: 5px;
  color: var(--text-subtle);
  font-size: 11px;
}

.asset-image-stage {
  display: grid;
  flex: 1;
  min-height: 0;
  padding: 24px;
  overflow: auto;
  place-items: center;
}

.asset-image-stage img {
  display: block;
  max-width: 100%;
  max-height: 100%;
  border: 1px solid var(--app-border);
  background: #fff;
  box-shadow: 0 10px 30px rgb(0 0 0 / 24%);
  object-fit: contain;
}

.asset-pdf-stage {
  display: flex;
  flex: 1;
  flex-direction: column;
  align-items: center;
  gap: 18px;
  min-height: 0;
  padding: 18px 24px 40px;
  overflow: auto;
  background: var(--bg);
}

.asset-pdf-stage :deep(.asset-pdf-page) {
  display: grid;
  justify-items: center;
  gap: 6px;
  flex: none;
}

.asset-pdf-stage :deep(.asset-pdf-label) {
  color: var(--text-subtle);
  font-size: 10px;
}

.asset-pdf-stage :deep(canvas) {
  display: block;
  max-width: 100%;
  height: auto !important;
  background: #fff;
  box-shadow: 0 8px 28px rgb(0 0 0 / 28%);
}

.spin {
  animation: spin 800ms linear infinite;
}

@container (max-width: 620px) {
  .asset-insert-panel {
    align-items: stretch;
    flex-direction: column;
  }

  .insert-fields {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }

  .insert-actions {
    justify-content: flex-end;
  }
}

@keyframes spin {
  to {
    transform: rotate(360deg);
  }
}

@media (prefers-reduced-motion: reduce) {
  .spin {
    animation-duration: 0.01ms !important;
  }
}
</style>
