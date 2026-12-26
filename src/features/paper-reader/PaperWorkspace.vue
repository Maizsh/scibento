<script setup lang="ts">
import {
  computed,
  nextTick,
  onBeforeUnmount,
  onMounted,
  ref,
  shallowRef,
} from "vue";
import { invoke, convertFileSrc } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { open } from "@tauri-apps/plugin-dialog";
import type { PDFDocumentLoadingTask, PDFDocumentProxy } from "pdfjs-dist";
import {
  Check,
  Copy,
  Highlighter,
  Languages,
  LoaderCircle,
  MessageSquareText,
  Sparkles,
  X,
} from "lucide-vue-next";
import PaperChatPane from "./PaperChatPane.vue";
import PdfReaderPane from "./PdfReaderPane.vue";
import { extractPaperContent, loadPdfDocument } from "./pdfExtraction";
import WindowWorkspace from "@/components/workspace/WindowWorkspace.vue";
import WorkspaceDragHandle from "@/components/workspace/WorkspaceDragHandle.vue";
import type { WorkspaceWindowDefinition } from "@/components/workspace/context";
import type {
  ChatMessage,
  PaperAnnotation,
  PaperDocument,
  PaperQuestionResponse,
  PaperQuote,
  PaperSelection,
  RegisterPaperContent,
  TranslationResult,
} from "./types";

type CodexPermissionMode =
  | "default"
  | "read-only"
  | "workspace"
  | "danger-full-access";

const props = withDefaults(
  defineProps<{
    permissionMode?: CodexPermissionMode;
  }>(),
  {
    permissionMode: "default",
  },
);

const windowWorkspace = ref<InstanceType<typeof WindowWorkspace> | null>(null);
const readerPane = ref<InstanceType<typeof PdfReaderPane> | null>(null);
const chatPane = ref<InstanceType<typeof PaperChatPane> | null>(null);
const paper = ref<PaperDocument | null>(null);
const pdfDocument = shallowRef<PDFDocumentProxy | null>(null);
let loadingTask: PDFDocumentLoadingTask | null = null;
const loading = ref(false);
const indexing = ref(false);
const indexingProgress = ref(0);
const readerError = ref("");
const annotations = ref<PaperAnnotation[]>([]);
const messages = ref<ChatMessage[]>([]);
const chatInput = ref("");
const chatRunning = ref(false);
const quotes = ref<PaperQuote[]>([]);
const coverageLabel = ref("");
const selection = ref<PaperSelection | null>(null);
const translation = ref<TranslationResult | null>(null);
const translationLoading = ref(false);
const translationError = ref("");
const copiedTranslation = ref(false);
let messageId = 1;
let unlistenOpenPdf: UnlistenFn | null = null;

function createPaperWindows(): WorkspaceWindowDefinition[] {
  const legacySplit = Number(window.localStorage.getItem("scibento.paperSplit"));
  const chatWeight =
    Number.isFinite(legacySplit) && legacySplit >= 28 && legacySplit <= 72
      ? legacySplit
      : 42;
  return [
    {
      id: "chat",
      title: "论文对话",
      shortLabel: "对话",
      minWidth: 300,
      defaultWeight: chatWeight,
    },
    {
      id: "reader",
      title: "PDF 阅读器",
      shortLabel: "阅读器",
      minWidth: 420,
      defaultWeight: 100 - chatWeight,
    },
  ];
}

const paperWindows = createPaperWindows();

const popoverStyle = computed(() => {
  const current = selection.value;
  if (!current) {
    return {};
  }
  const width = 344;
  const rect = current.popupRect;
  const left = Math.min(
    window.innerWidth - width / 2 - 12,
    Math.max(width / 2 + 12, rect.left + rect.width / 2),
  );
  const estimatedHeight = translation.value || translationLoading.value ? 240 : 112;
  let top = rect.bottom + 10;
  if (top + estimatedHeight > window.innerHeight - 12) {
    top = Math.max(64, rect.top - estimatedHeight - 10);
  }
  return {
    left: `${left}px`,
    top: `${top}px`,
  };
});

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

function coverageFromDocument(document: PaperDocument): string {
  if (!document.textLayer || document.charCount === 0) {
    return `扫描版 · 0/${document.pageCount} 页可检索文本`;
  }
  return `全文索引 · ${document.pageCount}/${document.pageCount} 页 · ${document.charCount} 字符`;
}

async function choosePdf() {
  try {
    const selected = await open({
      multiple: false,
      directory: false,
      filters: [{ name: "PDF 文档", extensions: ["pdf"] }],
    });
    const path = Array.isArray(selected) ? selected[0] : selected;
    if (path) {
      await openPdfPath(path);
    }
  } catch (error) {
    readerError.value = errorMessage(error);
  }
}

async function openPdfPath(path: string) {
  selection.value = null;
  translation.value = null;
  readerError.value = "";
  loading.value = true;
  indexing.value = false;
  indexingProgress.value = 0;
  messages.value = [];
  quotes.value = [];
  annotations.value = [];
  paper.value = null;
  windowWorkspace.value?.activate("reader");

  try {
    if (loadingTask) {
      await loadingTask.destroy().catch(() => undefined);
      loadingTask = null;
    }
    pdfDocument.value = null;

    let document = await invoke<PaperDocument>("import_paper", { path });
    const assetUrl = convertFileSrc(document.sourcePath);
    loadingTask = loadPdfDocument(assetUrl);
    const pdf = await loadingTask.promise;
    pdfDocument.value = pdf;

    if (document.indexed && document.pages.length) {
      paper.value = document;
      coverageLabel.value = coverageFromDocument(document);
      annotations.value = await invoke<PaperAnnotation[]>("list_paper_annotations", {
        docId: document.id,
      });
      return;
    }

    indexing.value = true;
    const extracted = await extractPaperContent(pdf, (progress) => {
      if (progress.stage === "outline") {
        indexingProgress.value = 2;
      } else {
        indexingProgress.value = Math.min(
          99,
          Math.round((progress.current / Math.max(1, progress.total)) * 100),
        );
      }
    });
    const content: RegisterPaperContent = {
      paperId: document.id,
      title: extracted.title || document.title,
      textLayer: extracted.textLayer,
      pages: extracted.pages,
      outline: extracted.outline,
      figures: extracted.figures,
    };
    document = await invoke<PaperDocument>("register_paper_content", { content });
    paper.value = document;
    coverageLabel.value = coverageFromDocument(document);
    indexingProgress.value = 100;
    annotations.value = await invoke<PaperAnnotation[]>("list_paper_annotations", {
      docId: document.id,
    });
  } catch (error) {
    readerError.value = errorMessage(error);
    paper.value = null;
    pdfDocument.value = null;
  } finally {
    loading.value = false;
    indexing.value = false;
  }
}

function handleSelection(value: PaperSelection | null) {
  selection.value = value;
  translation.value = null;
  translationError.value = "";
  translationLoading.value = false;
  copiedTranslation.value = false;
}

async function translateSelection() {
  const current = selection.value;
  if (!current || translationLoading.value) {
    return;
  }
  translationLoading.value = true;
  translationError.value = "";
  try {
    translation.value = await invoke<TranslationResult>("translate_selection", {
      request: {
        text: current.text,
        context: current.context,
        permissionMode: props.permissionMode,
      },
    });
  } catch (error) {
    translationError.value = errorMessage(error);
  } finally {
    translationLoading.value = false;
  }
}

function closeSelection() {
  selection.value = null;
  translation.value = null;
  translationError.value = "";
  translationLoading.value = false;
}

function queueQuote(quote: PaperQuote) {
  if (!quotes.value.some((item) => item.page === quote.page && item.text === quote.text)) {
    quotes.value.push(quote);
  }
}

async function askAboutSelection(explain: boolean) {
  const current = selection.value;
  if (!current || !paper.value) {
    return;
  }
  queueQuote({ page: current.page, text: current.text });
  closeSelection();
  windowWorkspace.value?.activate("chat");
  await nextTick();
  chatPane.value?.focusInput();
  if (explain && !chatRunning.value) {
    await sendQuestion("请解释这段内容的含义、关键概念，以及它在论文论证中的作用。");
  }
}

async function highlightSelection() {
  const current = selection.value;
  if (!current || !paper.value) {
    return;
  }
  try {
    const annotation = await invoke<PaperAnnotation>("save_paper_annotation", {
      annotation: {
        paperId: paper.value.id,
        pageNo: current.page,
        rects: current.rects,
        text: current.text,
      },
    });
    annotations.value.push(annotation);
    closeSelection();
  } catch (error) {
    translationError.value = errorMessage(error);
  }
}

async function useTranslationInChat() {
  const current = selection.value;
  if (!current || !translation.value) {
    return;
  }
  queueQuote({
    page: current.page,
    text: `原文：${current.text}\n译文：${translation.value.text}`,
  });
  closeSelection();
  windowWorkspace.value?.activate("chat");
  await nextTick();
  chatPane.value?.focusInput();
}

async function copyTranslation() {
  if (!translation.value) {
    return;
  }
  try {
    await navigator.clipboard.writeText(translation.value.text);
    copiedTranslation.value = true;
    window.setTimeout(() => {
      copiedTranslation.value = false;
    }, 1400);
  } catch (error) {
    translationError.value = errorMessage(error);
  }
}

async function sendQuestion(questionOverride?: string) {
  const question = (questionOverride ?? chatInput.value).trim();
  if (!paper.value || !question || chatRunning.value) {
    return;
  }
  const usedQuotes = quotes.value.splice(0);
  messages.value.push({
    id: messageId++,
    role: "user",
    content: question,
    quotes: usedQuotes,
  });
  if (questionOverride === undefined) {
    chatInput.value = "";
  }
  chatRunning.value = true;
  windowWorkspace.value?.activate("chat");

  try {
    const response = await invoke<PaperQuestionResponse>("run_paper_question", {
      request: {
        docId: paper.value.id,
        threadId: paper.value.threadId,
        question,
        quotes: usedQuotes,
        permissionMode: props.permissionMode,
      },
    });
    paper.value = {
      ...paper.value,
      threadId: response.threadId,
    };
    coverageLabel.value = response.coverageLabel;
    messages.value.push({
      id: messageId++,
      role: "assistant",
      content: response.answer,
      coverageLabel: response.coverageLabel,
    });
  } catch (error) {
    messages.value.push({
      id: messageId++,
      role: "assistant",
      content: `**请求未能完成**\n\n${errorMessage(error)}`,
      coverageLabel: coverageLabel.value,
    });
  } finally {
    chatRunning.value = false;
    await nextTick();
    chatPane.value?.focusInput();
  }
}

function removeQuote(index: number) {
  quotes.value.splice(index, 1);
}

async function jumpToPage(page: number) {
  windowWorkspace.value?.activate("reader");
  await nextTick();
  readerPane.value?.jumpToPage(page);
}

function handleExternalOpen(event: Event) {
  const detail = (event as CustomEvent<string | { path?: string }>).detail;
  const path = typeof detail === "string" ? detail : detail?.path;
  if (path) {
    void openPdfPath(path);
  }
}

onMounted(() => {
  window.addEventListener("paper:open-path", handleExternalOpen);
  if ("__TAURI_INTERNALS__" in window) {
    void listen("menu:open_pdf", () => {
      void choosePdf();
    }).then((unlisten) => {
      unlistenOpenPdf = unlisten;
    });
  }
});

onBeforeUnmount(() => {
  window.removeEventListener("paper:open-path", handleExternalOpen);
  unlistenOpenPdf?.();
  void loadingTask?.destroy();
});
</script>

<template>
  <div class="paper-workspace">
    <WindowWorkspace
      ref="windowWorkspace"
      :windows="paperWindows"
      storage-key="scibento.paperWindowLayout"
      default-active="reader"
      :compact-breakpoint="920"
    >
      <template #chat>
        <PaperChatPane
          ref="chatPane"
          v-model:input="chatInput"
          :paper="paper"
          :messages="messages"
          :running="chatRunning"
          :quotes="quotes"
          :coverage-label="coverageLabel"
          @send="sendQuestion"
          @quick="sendQuestion"
          @remove-quote="removeQuote"
          @jump-page="jumpToPage"
        >
          <template #drag-handle>
            <WorkspaceDragHandle window-id="chat" label="移动论文对话窗口" />
          </template>
        </PaperChatPane>
      </template>

      <template #reader>
        <PdfReaderPane
          ref="readerPane"
          :document="paper"
          :pdf-document="pdfDocument"
          :highlights="annotations"
          :loading="loading"
          :indexing="indexing"
          :indexing-progress="indexingProgress"
          :error="readerError"
          @open="choosePdf"
          @selected="handleSelection"
        >
          <template #drag-handle>
            <WorkspaceDragHandle window-id="reader" label="移动 PDF 阅读器窗口" />
          </template>
        </PdfReaderPane>
      </template>
    </WindowWorkspace>

    <Teleport to="body">
      <div
        v-if="selection"
        class="selection-popover"
        :style="popoverStyle"
        role="dialog"
        aria-label="选中文本操作"
      >
        <div v-if="!translation && !translationLoading" class="selection-toolbar">
          <span class="selection-page">第 {{ selection.page }} 页</span>
          <button type="button" @click="translateSelection">
            <Languages :size="16" aria-hidden="true" />
            翻译
          </button>
          <button type="button" @click="askAboutSelection(true)">
            <Sparkles :size="16" aria-hidden="true" />
            解释
          </button>
          <button type="button" @click="askAboutSelection(false)">
            <MessageSquareText :size="16" aria-hidden="true" />
            问 AI
          </button>
          <button type="button" @click="highlightSelection">
            <Highlighter :size="16" aria-hidden="true" />
            高亮
          </button>
          <button
            class="popover-close"
            type="button"
            aria-label="关闭划词工具"
            title="关闭"
            @click="closeSelection"
          >
            <X :size="16" />
          </button>
        </div>

        <div v-if="translationLoading" class="translation-loading">
          <LoaderCircle :size="18" class="spin" aria-hidden="true" />
          <span>正在翻译…</span>
        </div>

        <template v-if="translation">
          <div class="translation-heading">
            <span>{{ translation.cached ? "缓存翻译" : translation.provider }}</span>
            <strong>{{ translation.targetLanguage }}</strong>
            <button type="button" aria-label="关闭翻译" title="关闭" @click="closeSelection">
              <X :size="16" />
            </button>
          </div>
          <p class="translation-original">{{ translation.original }}</p>
          <p class="translation-text">{{ translation.text }}</p>
          <div class="translation-actions">
            <button type="button" @click="copyTranslation">
              <Check v-if="copiedTranslation" :size="15" aria-hidden="true" />
              <Copy v-else :size="15" aria-hidden="true" />
              {{ copiedTranslation ? "已复制" : "复制" }}
            </button>
            <button type="button" class="primary" @click="useTranslationInChat">
              <MessageSquareText :size="15" aria-hidden="true" />
              加入聊天
            </button>
          </div>
        </template>

        <div v-if="translationError" class="translation-error" role="alert">
          <span>{{ translationError }}</span>
          <button type="button" @click="translateSelection">重试</button>
        </div>
      </div>
    </Teleport>
  </div>
</template>

<style scoped>
.paper-workspace {
  display: grid;
  grid-template-rows: minmax(0, 1fr);
  width: 100%;
  height: 100%;
  min-width: 0;
  min-height: 0;
  overflow: hidden;
  background: #1e1e1e;
}

.selection-popover {
  position: fixed;
  z-index: 1000;
  width: 344px;
  padding: 7px;
  border: 1px solid #4a4a4a;
  border-radius: 13px;
  background: #292929;
  color: #e8e8e8;
  box-shadow: 0 18px 48px rgb(0 0 0 / 48%);
  transform: translateX(-50%);
}

.selection-toolbar {
  display: flex;
  align-items: center;
  gap: 2px;
}

.selection-page {
  margin: 0 5px 0 6px;
  color: #888;
  font-size: 11px;
  white-space: nowrap;
}

.selection-toolbar button,
.translation-heading button {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 4px;
  min-height: 34px;
  padding: 0 7px;
  border: 0;
  border-radius: 7px;
  background: transparent;
  color: #d3d3d3;
  cursor: pointer;
  font-size: 12px;
  white-space: nowrap;
}

.selection-toolbar button:hover,
.translation-heading button:hover {
  background: #3c3c3c;
  color: #fff;
}

.selection-toolbar .popover-close {
  width: 30px;
  margin-left: auto;
  padding: 0;
}

.translation-loading {
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 8px;
  min-height: 76px;
  color: #aab8ef;
  font-size: 13px;
}

.translation-heading {
  display: flex;
  align-items: center;
  gap: 7px;
  min-height: 34px;
  padding: 0 4px 0 7px;
}

.translation-heading span {
  color: #94a8ef;
  font-size: 11px;
  font-weight: 620;
}

.translation-heading strong {
  color: #8e8e8e;
  font-size: 11px;
  font-weight: 500;
}

.translation-heading button {
  width: 28px;
  margin-left: auto;
  padding: 0;
}

.translation-original {
  max-height: 60px;
  margin: 5px 6px 8px;
  overflow: auto;
  color: #929292;
  font-size: 11px;
  line-height: 1.45;
}

.translation-text {
  margin: 0 6px 10px;
  color: #f0f0f0;
  font-size: 14px;
  line-height: 1.6;
  white-space: pre-wrap;
  user-select: text;
}

.translation-actions {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 7px;
  padding: 0 4px 4px;
}

.translation-actions button,
.translation-error button {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 6px;
  min-height: 34px;
  border: 1px solid #4b4b4b;
  border-radius: 7px;
  background: #343434;
  color: #d6d6d6;
  cursor: pointer;
  font-size: 12px;
  font-weight: 580;
}

.translation-actions button:hover {
  background: #414141;
}

.translation-actions button.primary {
  border-color: #4964c5;
  background: #405fc9;
  color: #fff;
}

.translation-actions button.primary:hover {
  background: #5270da;
}

.translation-error {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  padding: 9px 7px 5px;
  color: #f0a39b;
  font-size: 12px;
}

.translation-error button {
  flex: none;
  min-height: 30px;
  padding: 0 10px;
}

.spin {
  animation: spin 0.9s linear infinite;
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
