<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { TextLayer, type PDFDocumentProxy, type RenderTask } from "pdfjs-dist/legacy/build/pdf.mjs";
import type { PaperAnnotation, PaperSelection } from "./types";

const props = defineProps<{
  pdfDocument: PDFDocumentProxy;
  pageNumber: number;
  pageWidth: number;
  pageHeight: number;
  scale: number;
  pageText: string;
  highlights: PaperAnnotation[];
}>();

const emit = defineEmits<{
  selected: [selection: PaperSelection | null];
  "sync-click": [position: { page: number; x: number; y: number }];
}>();

const canvasElement = ref<HTMLCanvasElement | null>(null);
const textLayerElement = ref<HTMLDivElement | null>(null);
let renderTask: RenderTask | null = null;
let textLayer: TextLayer | null = null;
let renderGeneration = 0;

const pageStyle = computed(() => ({
  width: `${Math.max(1, props.pageWidth * props.scale)}px`,
  height: `${Math.max(1, props.pageHeight * props.scale)}px`,
}));

const pageHighlights = computed(() =>
  props.highlights.filter((highlight) => highlight.pageNo === props.pageNumber),
);

async function renderPage() {
  const canvas = canvasElement.value;
  const container = textLayerElement.value;
  if (!canvas || !container) {
    return;
  }
  const generation = ++renderGeneration;
  renderTask?.cancel();
  textLayer?.cancel();
  textLayer = null;
  renderTask = null;
  container.replaceChildren();

  try {
    const page = await props.pdfDocument.getPage(props.pageNumber);
    if (generation !== renderGeneration) {
      return;
    }
    const viewport = page.getViewport({ scale: props.scale });
    const pixelRatio = Math.min(window.devicePixelRatio || 1, 2);
    canvas.width = Math.max(1, Math.floor(viewport.width * pixelRatio));
    canvas.height = Math.max(1, Math.floor(viewport.height * pixelRatio));
    canvas.style.width = `${viewport.width}px`;
    canvas.style.height = `${viewport.height}px`;
    const context = canvas.getContext("2d", { alpha: false });
    if (!context) {
      throw new Error("无法创建 PDF 画布");
    }

    renderTask = page.render({
      canvas,
      canvasContext: context,
      viewport,
      transform: pixelRatio !== 1 ? [pixelRatio, 0, 0, pixelRatio, 0, 0] : undefined,
    });
    await renderTask.promise;
    renderTask = null;
    if (generation !== renderGeneration) {
      return;
    }

    container.style.setProperty("--scale-factor", String(viewport.scale));
    container.style.setProperty("--user-unit", String(viewport.userUnit));
    container.style.setProperty(
      "--total-scale-factor",
      String(viewport.scale * viewport.userUnit),
    );
    container.style.setProperty("--scale-round-x", "1px");
    container.style.setProperty("--scale-round-y", "1px");

    const nextTextLayer = new TextLayer({
      textContentSource: await page.getTextContent(),
      container,
      viewport,
    });
    if (generation !== renderGeneration) {
      nextTextLayer.cancel();
      return;
    }
    textLayer = nextTextLayer;
    await nextTextLayer.render();
  } catch (error) {
    if (
      typeof error === "object" &&
      error !== null &&
      "name" in error &&
      error.name === "RenderingCancelledException"
    ) {
      return;
    }
    console.error("PDF page render failed", error);
  }
}

function handleSelection(event: MouseEvent) {
  if (event.detail > 1) {
    return;
  }
  const container = textLayerElement.value;
  const selection = window.getSelection();
  if (!container || !selection || selection.rangeCount === 0) {
    emit("selected", null);
    return;
  }
  const text = selection.toString().trim();
  if (!text) {
    emit("selected", null);
    return;
  }

  const range = selection.getRangeAt(0);
  const pageRect = container.getBoundingClientRect();
  const rects: [number, number, number, number][] = [];
  for (const rect of Array.from(range.getClientRects())) {
    const left = Math.max(rect.left, pageRect.left);
    const top = Math.max(rect.top, pageRect.top);
    const right = Math.min(rect.right, pageRect.right);
    const bottom = Math.min(rect.bottom, pageRect.bottom);
    if (right - left < 1 || bottom - top < 1) {
      continue;
    }
    rects.push([
      (left - pageRect.left) / pageRect.width,
      (top - pageRect.top) / pageRect.height,
      (right - pageRect.left) / pageRect.width,
      (bottom - pageRect.top) / pageRect.height,
    ]);
  }
  if (!rects.length) {
    emit("selected", null);
    return;
  }

  const popup = range.getBoundingClientRect();
  emit("selected", {
    text,
    page: props.pageNumber,
    context: surroundingContext(text, props.pageText),
    rects,
    popupRect: {
      left: popup.left,
      top: popup.top,
      right: popup.right,
      bottom: popup.bottom,
      width: popup.width,
      height: popup.height,
    },
  });
}

function handleDoubleClick(event: MouseEvent) {
  const page = event.currentTarget as HTMLElement;
  const rect = page.getBoundingClientRect();
  const x = Math.min(
    props.pageWidth,
    Math.max(0, (event.clientX - rect.left) / props.scale),
  );
  const y = Math.min(
    props.pageHeight,
    Math.max(0, (event.clientY - rect.top) / props.scale),
  );
  window.getSelection()?.removeAllRanges();
  emit("selected", null);
  emit("sync-click", { page: props.pageNumber, x, y });
}

function surroundingContext(selected: string, pageText: string): string {
  const normalizedPage = pageText.replace(/\s+/g, " ").trim();
  const normalizedSelected = selected.replace(/\s+/g, " ").trim();
  const index = normalizedPage.indexOf(normalizedSelected);
  if (index === -1) {
    return normalizedSelected;
  }
  const start = Math.max(0, index - 420);
  const end = Math.min(normalizedPage.length, index + normalizedSelected.length + 420);
  return normalizedPage.slice(start, end).trim();
}

onMounted(() => {
  void renderPage();
});

watch(
  () => [props.pageNumber, props.scale, props.pdfDocument] as const,
  () => {
    void renderPage();
  },
);

onBeforeUnmount(() => {
  renderGeneration += 1;
  renderTask?.cancel();
  textLayer?.cancel();
});
</script>

<template>
  <div
    class="pdf-page"
    :style="pageStyle"
    :data-page-number="pageNumber"
    @mouseup="handleSelection"
    @dblclick.stop.prevent="handleDoubleClick"
  >
    <canvas ref="canvasElement" aria-hidden="true"></canvas>
    <div class="pdf-highlights" aria-hidden="true">
      <template v-for="highlight in pageHighlights" :key="highlight.id">
        <span
          v-for="(rect, rectIndex) in highlight.rects"
          :key="`${highlight.id}-${rectIndex}`"
          class="pdf-highlight-box"
          :style="{
            left: `${rect[0] * 100}%`,
            top: `${rect[1] * 100}%`,
            width: `${(rect[2] - rect[0]) * 100}%`,
            height: `${(rect[3] - rect[1]) * 100}%`,
          }"
        ></span>
      </template>
    </div>
    <div ref="textLayerElement" class="textLayer"></div>
  </div>
</template>

<style scoped>
.pdf-page {
  position: relative;
  flex: none;
  overflow: hidden;
  background: #fff;
  box-shadow: 0 12px 34px rgb(0 0 0 / 32%);
  user-select: none;
}

.pdf-page canvas {
  position: absolute;
  inset: 0;
  display: block;
}

.pdf-highlights {
  position: absolute;
  z-index: 1;
  inset: 0;
  pointer-events: none;
}

.pdf-highlight-box {
  position: absolute;
  border-radius: 2px;
  background: rgb(68 107 228 / 30%);
  box-shadow: 0 0 0 1px rgb(68 107 228 / 25%);
  mix-blend-mode: multiply;
}

.textLayer {
  color-scheme: only light;
  position: absolute;
  z-index: 2;
  inset: 0;
  overflow: clip;
  line-height: 1;
  text-align: initial;
  letter-spacing: normal;
  word-spacing: normal;
  text-size-adjust: none;
  forced-color-adjust: none;
  transform-origin: 0 0;
  --min-font-size: 1;
  --text-scale-factor: calc(var(--total-scale-factor) * var(--min-font-size));
  --min-font-size-inv: calc(1 / var(--min-font-size));
}

.textLayer :deep(:is(span, br)) {
  position: absolute;
  color: transparent;
  white-space: pre;
  cursor: text;
  transform-origin: 0% 0%;
  user-select: text;
}

.textLayer :deep(> :not(.markedContent)),
.textLayer :deep(.markedContent span:not(.markedContent)) {
  z-index: 1;
  --font-height: 0;
  font-size: calc(var(--text-scale-factor) * var(--font-height));
  --scale-x: 1;
  --rotate: 0deg;
  transform: rotate(var(--rotate)) scaleX(var(--scale-x))
    scale(var(--min-font-size-inv));
}

.textLayer :deep(.markedContent) {
  display: contents;
}

.textLayer :deep(::selection) {
  background: rgb(68 107 228 / 42%);
  color: transparent;
}

.textLayer :deep(br::selection) {
  background: transparent;
}
</style>
