<script setup lang="ts">
import {
  computed,
  nextTick,
  onBeforeUnmount,
  onMounted,
  ref,
  watch,
} from "vue";
import {
  ChevronLeft,
  ChevronRight,
  CircleAlert,
  FileUp,
  Images,
  ListTree,
  LoaderCircle,
  Search,
  X,
  ZoomIn,
  ZoomOut,
} from "lucide-vue-next";
import type { PDFDocumentProxy } from "pdfjs-dist";
import PdfViewer from "./PdfViewer.vue";
import type {
  PaperAnnotation,
  PaperDocument,
  PaperSelection,
} from "./types";

const props = defineProps<{
  document: PaperDocument | null;
  pdfDocument: PDFDocumentProxy | null;
  highlights: PaperAnnotation[];
  loading: boolean;
  indexing: boolean;
  indexingProgress: number;
  error: string;
}>();

const emit = defineEmits<{
  open: [];
  selected: [selection: PaperSelection | null];
}>();

const viewer = ref<InstanceType<typeof PdfViewer> | null>(null);
const stageElement = ref<HTMLDivElement | null>(null);
const currentPage = ref(1);
const scale = ref(1.15);
const fitMode = ref(true);
const sidePanel = ref<"outline" | "figures" | null>(null);
const searchOpen = ref(false);
const searchQuery = ref("");
const searchIndex = ref(0);
let resizeObserver: ResizeObserver | null = null;

const pages = computed(() => props.document?.pages ?? []);
const pageCount = computed(() => pages.value.length);
const zoomPercent = computed(() => Math.round(scale.value * 100));
const searchMatches = computed(() => {
  const query = searchQuery.value.trim().toLowerCase();
  if (query.length < 2) {
    return [];
  }
  return pages.value
    .filter((page) => page.text.toLowerCase().includes(query))
    .map((page) => {
      const source = page.text.replace(/\s+/g, " ");
      const index = source.toLowerCase().indexOf(query);
      const start = Math.max(0, index - 42);
      const end = Math.min(source.length, index + query.length + 70);
      return {
        pageNo: page.pageNo,
        snippet: `${start > 0 ? "…" : ""}${source.slice(start, end)}${end < source.length ? "…" : ""}`,
      };
    });
});
const activeSearchMatch = computed(() => searchMatches.value[searchIndex.value] ?? null);

function clamp(value: number, min: number, max: number): number {
  return Math.min(max, Math.max(min, value));
}

function updateFitScale() {
  const stage = stageElement.value;
  const largestWidth = Math.max(1, ...pages.value.map((page) => page.width));
  if (!stage || !pages.value.length) {
    return;
  }
  const available = Math.max(320, stage.clientWidth - 76);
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

function jumpToPage(pageNo: number, smooth = true) {
  if (!pageCount.value) {
    return;
  }
  const next = clamp(Math.round(pageNo), 1, pageCount.value);
  currentPage.value = next;
  viewer.value?.scrollToPage(next, smooth);
}

function onPageVisible(pageNo: number) {
  currentPage.value = pageNo;
}

function handlePageInput(event: Event) {
  const value = Number((event.target as HTMLInputElement).value);
  if (Number.isFinite(value)) {
    jumpToPage(value, false);
  }
}

function toggleSearch() {
  searchOpen.value = !searchOpen.value;
  if (searchOpen.value) {
    sidePanel.value = null;
  } else {
    searchQuery.value = "";
  }
}

function togglePanel(panel: "outline" | "figures") {
  sidePanel.value = sidePanel.value === panel ? null : panel;
  if (sidePanel.value) {
    searchOpen.value = false;
    searchQuery.value = "";
  }
}

function cycleSearch(direction: number) {
  if (!searchMatches.value.length) {
    return;
  }
  const next =
    (searchIndex.value + direction + searchMatches.value.length) %
    searchMatches.value.length;
  searchIndex.value = next;
  jumpToPage(searchMatches.value[next].pageNo);
}

watch(searchQuery, () => {
  searchIndex.value = 0;
});

watch(
  () => props.document?.id,
  () => {
    const progress=JSON.parse(localStorage.getItem("paper.progress."+props.document?.id)||"null")
    currentPage.value=progress?.page||1
    fitMode.value=progress?.fit??true
    scale.value=progress?.scale||1.15
    sidePanel.value = null;
    searchOpen.value = false;
    searchQuery.value = "";
    void nextTick(()=>{if(fitMode.value)updateFitScale();if(progress)jumpToPage(progress.page,false)});
  },
);

watch([currentPage,scale,fitMode,pageCount],()=>{
 const doc=props.document
 if(doc&&pageCount.value)localStorage.setItem("paper.progress."+doc.id,JSON.stringify({page:currentPage.value,total:pageCount.value,fit:fitMode.value,scale:scale.value,path:doc.sourcePath}))
},{flush:"post"})
watch(
  () => pages.value.length,
  () => {
    if(fitMode.value)void nextTick(updateFitScale);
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
  void nextTick(updateFitScale);
});

onBeforeUnmount(() => {
  resizeObserver?.disconnect();
});

defineExpose({ jumpToPage });
</script>

<template>
  <section class="reader-pane" aria-label="PDF 阅读器">
    <header class="reader-toolbar">
      <div class="reader-toolbar-group document-group">
        <slot name="drag-handle" />
        <button
          v-if="document"
          class="reader-tool-button open-button"
          type="button"
          title="打开 PDF"
          aria-label="打开 PDF"
          @click="emit('open')"
        >
          <FileUp :size="18" aria-hidden="true" />
        </button>
        <div v-if="document" class="document-title" :title="document.title">
          <strong>{{ document.title }}</strong>
          <span>{{ document.pageCount }} 页</span>
        </div>
        <span v-else class="document-placeholder-title">尚未打开论文</span>
      </div>

      <div v-if="document && pdfDocument" class="reader-toolbar-group page-group">
        <button
          class="reader-tool-button"
          type="button"
          aria-label="上一页"
          title="上一页"
          :disabled="currentPage <= 1"
          @click="jumpToPage(currentPage - 1)"
        >
          <ChevronLeft :size="18" />
        </button>
        <label class="page-number-input">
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
          class="reader-tool-button"
          type="button"
          aria-label="下一页"
          title="下一页"
          :disabled="currentPage >= pageCount"
          @click="jumpToPage(currentPage + 1)"
        >
          <ChevronRight :size="18" />
        </button>
      </div>

      <div v-if="document && pdfDocument" class="reader-toolbar-group zoom-group">
        <button
          class="reader-tool-button"
          type="button"
          aria-label="缩小"
          title="缩小"
          @click="changeZoom(-0.1)"
        >
          <ZoomOut :size="18" />
        </button>
        <button class="zoom-value" type="button" title="适应宽度" @click="fitWidth">
          {{ zoomPercent }}%
        </button>
        <button
          class="reader-tool-button"
          type="button"
          aria-label="放大"
          title="放大"
          @click="changeZoom(0.1)"
        >
          <ZoomIn :size="18" />
        </button>
        <span class="toolbar-divider"></span>
        <button
          class="reader-tool-button"
          :class="{ active: searchOpen }"
          type="button"
          aria-label="搜索 PDF"
          title="搜索 PDF"
          :aria-expanded="searchOpen"
          @click="toggleSearch"
        >
          <Search :size="18" />
        </button>
        <button
          class="reader-tool-button"
          v-if="document.outline.length"
          :class="{ active: sidePanel === 'outline' }"
          type="button"
          aria-label="论文目录"
          title="论文目录"
          :aria-expanded="sidePanel === 'outline'"
          @click="togglePanel('outline')"
        >
          <ListTree :size="18" />
        </button>
        <button
          class="reader-tool-button"
          v-if="document.figures.length"
          :class="{ active: sidePanel === 'figures' }"
          type="button"
          aria-label="图表列表"
          title="图表列表"
          :aria-expanded="sidePanel === 'figures'"
          @click="togglePanel('figures')"
        >
          <Images :size="18" />
        </button>
      </div>
    </header>

    <div ref="stageElement" class="reader-stage">
      <div v-if="loading || (document && !pdfDocument)" class="reader-loading">
        <LoaderCircle :size="28" class="spin" aria-hidden="true" />
        <strong>正在读取 PDF</strong>
      </div>

      <div v-else-if="!document || !pdfDocument" class="reader-empty">
        <div class="reader-empty-icon"><FileUp :size="30" aria-hidden="true" /></div>
        <strong>打开 PDF 开始阅读</strong>
        <button type="button" @click="emit('open')">选择 PDF 文件</button>
      </div>

      <PdfViewer
        v-else
        ref="viewer"
        :pdf-document="pdfDocument"
        :pages="pages"
        :scale="scale"
        :highlights="highlights"
        @page-visible="onPageVisible"
        @selected="emit('selected', $event)"
      />

      <div v-if="indexing" class="indexing-toast" role="status">
        <LoaderCircle :size="15" class="spin" aria-hidden="true" />
        <span>正在建立全文索引 · {{ indexingProgress }}%</span>
      </div>

      <div v-if="error" class="reader-error" role="alert">
        <CircleAlert :size="17" aria-hidden="true" />
        <span>{{ error }}</span>
      </div>

      <div v-if="searchOpen" class="search-panel">
        <div class="search-input-row">
          <Search :size="16" aria-hidden="true" />
          <input
            v-model="searchQuery"
            type="search"
            placeholder="搜索论文正文"
            aria-label="搜索论文正文"
            autofocus
          />
          <button type="button" aria-label="关闭搜索" title="关闭搜索" @click="toggleSearch">
            <X :size="16" />
          </button>
        </div>
        <div v-if="searchQuery.trim().length >= 2" class="search-results">
          <div class="search-summary">
            <span v-if="searchMatches.length">
              {{ searchIndex + 1 }} / {{ searchMatches.length }}
            </span>
            <span v-else>无匹配结果</span>
            <div v-if="searchMatches.length" class="search-nav">
              <button type="button" aria-label="上一个结果" @click="cycleSearch(-1)">
                <ChevronLeft :size="16" />
              </button>
              <button type="button" aria-label="下一个结果" @click="cycleSearch(1)">
                <ChevronRight :size="16" />
              </button>
            </div>
          </div>
          <button
            v-for="(match, index) in searchMatches.slice(0, 12)"
            :key="`${match.pageNo}-${index}`"
            class="search-result"
            :class="{ active: activeSearchMatch === match }"
            type="button"
            @click="jumpToPage(match.pageNo); searchIndex = index"
          >
            <strong>第 {{ match.pageNo }} 页</strong>
            <span>{{ match.snippet }}</span>
          </button>
        </div>
      </div>

      <aside v-if="sidePanel && document" class="reader-side-panel">
        <header>
          <strong>{{ sidePanel === "outline" ? "论文目录" : "图表列表" }}</strong>
          <button type="button" aria-label="关闭侧栏" title="关闭侧栏" @click="sidePanel = null">
            <X :size="17" />
          </button>
        </header>
        <div class="reader-side-content">
          <template v-if="sidePanel === 'outline'">
            <button
              v-for="(item, index) in document.outline"
              :key="`${item.pageNo}-${index}`"
              class="outline-item"
              type="button"
              @click="jumpToPage(item.pageNo)"
            >
              <span>{{ item.title }}</span>
              <small>{{ item.pageNo }}</small>
            </button>
            <p v-if="!document.outline.length" class="side-empty">该 PDF 没有目录信息</p>
          </template>
          <template v-else>
            <button
              v-for="figure in document.figures"
              :key="figure.id"
              class="figure-item"
              type="button"
              @click="jumpToPage(figure.pageNo)"
            >
              <strong>{{ figure.label }} · 第 {{ figure.pageNo }} 页</strong>
              <span>{{ figure.caption }}</span>
            </button>
            <p v-if="!document.figures.length" class="side-empty">未识别到图表标题</p>
          </template>
        </div>
      </aside>
    </div>
  </section>
</template>

<style scoped>
.reader-pane {
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  grid-template-rows: 48px minmax(0, 1fr);
  width: 100%;
  max-width: 100%;
  min-width: 0;
  min-height: 0;
  overflow: hidden;
  background: #171717;
  container-type: inline-size;
}

.reader-toolbar {
  position: relative;
  z-index: 8;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  width: 100%;
  max-width: 100%;
  min-width: 0;
  padding: 0 10px;
  border-bottom: 1px solid #303030;
  background: #222;
}

.reader-toolbar-group {
  display: flex;
  align-items: center;
  gap: 4px;
  min-width: 0;
}

.document-group {
  flex: 1 1 auto;
}

.document-title {
  display: flex;
  flex-direction: column;
  min-width: 0;
  margin-left: 5px;
}

.document-title strong {
  overflow: hidden;
  color: #e5e5e5;
  font-size: 12px;
  font-weight: 600;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.document-title span,
.document-placeholder-title {
  color: #8e8e8e;
  font-size: 10px;
}

.reader-tool-button,
.search-input-row button,
.reader-side-panel header button {
  display: grid;
  flex: none;
  width: 34px;
  height: 34px;
  padding: 0;
  place-items: center;
  border: 0;
  border-radius: 7px;
  background: transparent;
  color: #aaa;
  cursor: pointer;
  transition:
    background-color 150ms ease,
    color 150ms ease;
}

.reader-tool-button:hover:not(:disabled),
.reader-tool-button.active,
.search-input-row button:hover,
.reader-side-panel header button:hover {
  background: #373737;
  color: #fff;
}

.reader-tool-button:disabled {
  cursor: default;
  opacity: 0.3;
}

.open-button {
  color: #b9c8ff;
}

.page-group {
  flex: none;
}

.page-number-input {
  display: flex;
  align-items: center;
  gap: 4px;
  color: #8f8f8f;
  font-size: 12px;
}

.page-number-input input {
  width: 38px;
  height: 30px;
  padding: 0;
  border: 1px solid #3f3f3f;
  border-radius: 6px;
  outline: 0;
  background: #2c2c2c;
  color: #eee;
  font-size: 12px;
  text-align: center;
  appearance: textfield;
}

.page-number-input input::-webkit-inner-spin-button,
.page-number-input input::-webkit-outer-spin-button {
  appearance: none;
}

.zoom-group {
  flex: none;
}

.zoom-value {
  min-width: 48px;
  height: 32px;
  padding: 0 5px;
  border: 0;
  border-radius: 6px;
  background: transparent;
  color: #c5c5c5;
  cursor: pointer;
  font-size: 11px;
  font-variant-numeric: tabular-nums;
}

.zoom-value:hover {
  background: #373737;
}

.toolbar-divider {
  width: 1px;
  height: 20px;
  margin: 0 4px;
  background: #3c3c3c;
}

.reader-stage {
  position: relative;
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  width: 100%;
  max-width: 100%;
  min-width: 0;
  min-height: 0;
  overflow: hidden;
}

.reader-stage > :deep(.pdf-scroll) {
  grid-area: 1 / 1;
}

.reader-loading,
.reader-empty {
  display: flex;
  align-items: center;
  justify-content: center;
  flex-direction: column;
  color: #9a9a9a;
}

.reader-loading {
  gap: 12px;
}

.reader-loading strong,
.reader-empty strong {
  color: #c9c9c9;
  font-size: 14px;
  font-weight: 560;
}

.reader-empty-icon {
  display: grid;
  width: 62px;
  height: 62px;
  margin-bottom: 16px;
  place-items: center;
  border: 1px solid #414141;
  border-radius: 16px;
  background: #242424;
  color: #9fb1f4;
}

.reader-empty button {
  min-height: 38px;
  margin-top: 18px;
  padding: 0 16px;
  border: 1px solid #4663c6;
  border-radius: 9px;
  background: #3858bf;
  color: #fff;
  cursor: pointer;
  font-size: 13px;
  font-weight: 600;
}

.reader-empty button:hover {
  background: #4568d7;
}

.indexing-toast,
.reader-error {
  position: absolute;
  z-index: 12;
  left: 50%;
  display: inline-flex;
  align-items: center;
  gap: 8px;
  max-width: calc(100% - 36px);
  min-height: 34px;
  padding: 0 13px;
  border-radius: 9px;
  box-shadow: 0 8px 24px rgb(0 0 0 / 30%);
  font-size: 12px;
  transform: translateX(-50%);
}

.indexing-toast {
  top: 12px;
  border: 1px solid #465577;
  background: #273246;
  color: #cbd7ff;
}

.reader-error {
  bottom: 16px;
  border: 1px solid #74433f;
  background: #3a2625;
  color: #ffc2bc;
}

.search-panel {
  position: absolute;
  z-index: 15;
  top: 10px;
  right: 12px;
  width: min(350px, calc(100% - 24px));
  overflow: hidden;
  border: 1px solid #444;
  border-radius: 12px;
  background: #282828;
  box-shadow: 0 16px 40px rgb(0 0 0 / 42%);
}

.search-input-row {
  display: grid;
  grid-template-columns: 20px minmax(0, 1fr) 34px;
  align-items: center;
  gap: 6px;
  min-height: 44px;
  padding: 0 6px 0 12px;
  color: #999;
}

.search-input-row input {
  min-width: 0;
  border: 0;
  outline: 0;
  background: transparent;
  color: #eee;
  font-size: 13px;
}

.search-results {
  max-height: 360px;
  overflow: auto;
  border-top: 1px solid #3c3c3c;
  padding: 6px;
}

.search-summary {
  display: flex;
  align-items: center;
  justify-content: space-between;
  min-height: 32px;
  padding: 0 7px;
  color: #9f9f9f;
  font-size: 11px;
}

.search-nav {
  display: flex;
  gap: 2px;
}

.search-nav button {
  display: grid;
  width: 28px;
  height: 28px;
  padding: 0;
  place-items: center;
  border: 0;
  border-radius: 6px;
  background: transparent;
  color: #bbb;
  cursor: pointer;
}

.search-nav button:hover {
  background: #3b3b3b;
}

.search-result {
  display: flex;
  flex-direction: column;
  gap: 3px;
  width: 100%;
  padding: 8px 9px;
  border: 0;
  border-radius: 8px;
  background: transparent;
  color: #aaa;
  cursor: pointer;
  text-align: left;
}

.search-result:hover,
.search-result.active {
  background: #363c50;
}

.search-result strong {
  color: #d9e1ff;
  font-size: 11px;
}

.search-result span {
  overflow: hidden;
  font-size: 12px;
  line-height: 1.45;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.reader-side-panel {
  position: absolute;
  z-index: 14;
  top: 0;
  bottom: 0;
  left: 0;
  display: grid;
  grid-template-rows: 46px minmax(0, 1fr);
  width: min(280px, 78%);
  border-right: 1px solid #3e3e3e;
  background: #242424;
  box-shadow: 12px 0 32px rgb(0 0 0 / 30%);
}

.reader-side-panel header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 0 9px 0 14px;
  border-bottom: 1px solid #3a3a3a;
}

.reader-side-panel header strong {
  font-size: 13px;
  font-weight: 620;
}

.reader-side-content {
  min-height: 0;
  overflow: auto;
  padding: 8px;
}

.outline-item,
.figure-item {
  width: 100%;
  border: 0;
  border-radius: 8px;
  background: transparent;
  color: #c5c5c5;
  cursor: pointer;
  text-align: left;
}

.outline-item:hover,
.figure-item:hover {
  background: #343434;
  color: #fff;
}

.outline-item {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  min-height: 36px;
  padding: 6px 9px;
  font-size: 12px;
}

.outline-item span {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.outline-item small {
  color: #888;
  font-size: 10px;
}

.figure-item {
  display: flex;
  flex-direction: column;
  gap: 4px;
  padding: 9px;
}

.figure-item strong {
  color: #dce3ff;
  font-size: 12px;
  font-weight: 600;
}

.figure-item span {
  color: #9f9f9f;
  font-size: 11px;
  line-height: 1.45;
}

.side-empty {
  margin: 20px 8px;
  color: #888;
  font-size: 12px;
}

.spin {
  animation: spin 0.9s linear infinite;
}

@keyframes spin {
  to {
    transform: rotate(360deg);
  }
}

@container (max-width: 760px) {
  .reader-toolbar {
    gap: 4px;
    padding: 0 6px;
  }

  .document-title span,
  .zoom-value {
    display: none;
  }

  .reader-tool-button {
    width: 30px;
    height: 30px;
  }

  .toolbar-divider {
    margin: 0 1px;
  }
}

@container (max-width: 620px) {
  .document-title {
    display: none;
  }

  .zoom-group > button:nth-of-type(1),
  .zoom-group > button:nth-of-type(3) {
    display: none;
  }

  .reader-toolbar {
    padding: 0 4px;
  }
}

@media (max-width: 1180px) {
  .reader-toolbar {
    padding: 0 6px;
  }
}
</style>
