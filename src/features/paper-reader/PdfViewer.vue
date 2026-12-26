<script setup lang="ts">
import { nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import type { PDFDocumentProxy } from "pdfjs-dist";
import PdfPage from "./PdfPage.vue";
import type { PaperAnnotation, PaperPage, PaperSelection } from "./types";

const props = defineProps<{
  pdfDocument: PDFDocumentProxy;
  pages: PaperPage[];
  scale: number;
  highlights: PaperAnnotation[];
}>();

const emit = defineEmits<{
  selected: [selection: PaperSelection | null];
  "sync-click": [position: { page: number; x: number; y: number }];
  "page-visible": [page: number];
}>();

const scrollElement = ref<HTMLDivElement | null>(null);
const visiblePages = ref<Set<number>>(new Set([1]));
let observer: IntersectionObserver | null = null;
let scrollFrame = 0;

function observePages() {
  const root = scrollElement.value;
  if (!root) {
    return;
  }
  observer?.disconnect();
  observer = new IntersectionObserver(
    (entries) => {
      const next = new Set(visiblePages.value);
      for (const entry of entries) {
        const page = Number((entry.target as HTMLElement).dataset.pageNumber);
        if (!page) {
          continue;
        }
        if (entry.isIntersecting) {
          next.add(page);
        } else {
          next.delete(page);
        }
      }
      if (!next.size) {
        next.add(1);
      }
      visiblePages.value = next;
    },
    {
      root,
      rootMargin: "900px 0px",
      threshold: 0.01,
    },
  );
  root.querySelectorAll<HTMLElement>("[data-page-shell]").forEach((element) => {
    observer?.observe(element);
  });
}

function handleScroll() {
  if (scrollFrame) {
    return;
  }
  scrollFrame = requestAnimationFrame(() => {
    scrollFrame = 0;
    const root = scrollElement.value;
    if (!root) {
      return;
    }
    const rootRect = root.getBoundingClientRect();
    const anchor = rootRect.top + rootRect.height * 0.3;
    const pageElements = root.querySelectorAll<HTMLElement>("[data-page-shell]");
    let current = 1;
    for (const element of pageElements) {
      const rect = element.getBoundingClientRect();
      if (rect.bottom >= anchor) {
        current = Number(element.dataset.pageNumber) || 1;
        break;
      }
    }
    emit("page-visible", current);
  });
}

function scrollToPage(pageNo: number, smooth = true) {
  const root = scrollElement.value;
  if (!root) {
    return;
  }
  const target = root.querySelector<HTMLElement>(`[data-page-shell][data-page-number="${pageNo}"]`);
  if (!target) {
    return;
  }
  const top = Math.max(0, target.offsetTop - 20);
  root.scrollTo({
    top,
    behavior: smooth && !window.matchMedia("(prefers-reduced-motion: reduce)").matches ? "smooth" : "auto",
  });
  emit("page-visible", pageNo);

  if (!visiblePages.value.has(pageNo)) {
    const next = new Set(visiblePages.value);
    next.add(pageNo);
    visiblePages.value = next;
  }
}

async function refreshObserver() {
  await nextTick();
  observePages();
}

onMounted(() => {
  void refreshObserver();
});

watch(
  () => [props.pdfDocument, props.pages] as const,
  () => {
    visiblePages.value = new Set([1]);
    void refreshObserver();
  },
);

onBeforeUnmount(() => {
  observer?.disconnect();
  if (scrollFrame) {
    cancelAnimationFrame(scrollFrame);
  }
});

defineExpose({ scrollToPage });
</script>

<template>
  <div
    ref="scrollElement"
    class="pdf-scroll"
    tabindex="0"
    aria-label="PDF 页面"
    @scroll.passive="handleScroll"
  >
    <div
      v-for="page in pages"
      :key="page.pageNo"
      class="page-shell"
      :data-page-shell="page.pageNo"
      :data-page-number="page.pageNo"
      :style="{
        width: `${Math.max(1, page.width * scale)}px`,
        height: `${Math.max(1, page.height * scale)}px`,
      }"
    >
      <PdfPage
        v-if="visiblePages.has(page.pageNo)"
        :pdf-document="pdfDocument"
        :page-number="page.pageNo"
        :page-width="page.width"
        :page-height="page.height"
        :scale="scale"
        :page-text="page.text"
        :highlights="highlights"
        @selected="emit('selected', $event)"
        @sync-click="emit('sync-click', $event)"
      />
      <div v-else class="page-placeholder" aria-hidden="true"></div>
    </div>
  </div>
</template>

<style scoped>
.pdf-scroll {
  position: relative;
  display: flex;
  align-items: center;
  flex-direction: column;
  gap: 18px;
  min-width: 0;
  min-height: 0;
  overflow: auto;
  padding: 18px 34px 52px;
  outline: none;
  background: #171717;
}

.pdf-scroll:focus-visible {
  box-shadow: inset 0 0 0 2px #6f8fff;
}

.page-shell {
  position: relative;
  flex: none;
  overflow: hidden;
  background: #fff;
  box-shadow: 0 12px 34px rgb(0 0 0 / 32%);
}

.page-placeholder {
  position: absolute;
  inset: 0;
  background: #ececec;
}
</style>
