<script setup lang="ts">
import { computed, nextTick, ref, watch } from "vue";
import {
  ArrowUp,
  BookOpen,
  Check,
  LoaderCircle,
  MessageSquareText,
  ShieldCheck,
  X,
} from "lucide-vue-next";
import { marked } from "marked";
import DOMPurify from "dompurify";
import type { ChatMessage, PaperDocument, PaperQuote } from "./types";

const props = defineProps<{
  paper: PaperDocument | null;
  messages: ChatMessage[];
  running: boolean;
  quotes: PaperQuote[];
  coverageLabel: string;
}>();

const input = defineModel<string>("input", { default: "" });
const emit = defineEmits<{
  send: [question?: string];
  quick: [question: string];
  "remove-quote": [index: number];
  "jump-page": [page: number];
}>();

const inputElement = ref<HTMLTextAreaElement | null>(null);
const messageList = ref<HTMLDivElement | null>(null);
const quickPrompts = ["总结全文", "研究问题", "方法与创新点", "实验设计", "结论与局限"];
const canSend = computed(() => Boolean(props.paper) && !props.running && input.value.trim().length > 0);

function renderMarkdown(content: string): string {
  const html = marked.parse(content, {
    async: false,
    breaks: true,
    gfm: true,
  });
  return DOMPurify.sanitize(String(html), {
    FORBID_TAGS: ["style", "iframe", "object", "embed", "form", "input"],
    FORBID_ATTR: ["style", "onerror", "onclick"],
  });
}

function handleMessageClick(event: MouseEvent) {
  const target = event.target as HTMLElement | null;
  const anchor = target?.closest<HTMLAnchorElement>("a[href]");
  if (!anchor) {
    return;
  }
  event.preventDefault();
  const href = anchor.getAttribute("href") ?? "";
  if (href.startsWith("#page-")) {
    const page = Number(href.slice("#page-".length));
    if (Number.isFinite(page)) {
      emit("jump-page", page);
    }
  }
}

function handleSubmit(question?: string) {
  if (!props.paper || props.running) {
    return;
  }
  if (question === undefined && !canSend.value) {
    return;
  }
  emit("send", question);
}

function focusInput() {
  void nextTick(() => inputElement.value?.focus());
}

watch(
  () => props.messages.length,
  () => {
    void nextTick(() => {
      if (messageList.value) {
        messageList.value.scrollTop = messageList.value.scrollHeight;
      }
    });
  },
);

defineExpose({ focusInput });
</script>

<template>
  <section class="paper-chat" aria-label="论文问答">
    <header class="chat-header">
      <slot name="drag-handle" />
      <div class="chat-heading">
        <BookOpen :size="18" aria-hidden="true" />
        <div>
          <strong :title="paper?.title">{{ paper?.title ?? "论文问答" }}</strong>
          <span v-if="paper">{{ coverageLabel || "正在准备全文上下文" }}</span>
        </div>
      </div>
      <span v-if="paper" class="coverage-pill" title="当前问题将基于论文全文上下文">
        <Check :size="13" aria-hidden="true" />
        全文
      </span>
    </header>

    <div ref="messageList" class="chat-messages" aria-live="polite">
      <div v-if="!messages.length" class="chat-empty">
        <div class="chat-empty-icon">
          <MessageSquareText :size="26" aria-hidden="true" />
        </div>
        <strong>{{ paper ? "围绕这篇论文提问" : "打开论文后开始对话" }}</strong>
        <div v-if="paper" class="quick-prompts">
          <button
            v-for="prompt in quickPrompts"
            :key="prompt"
            type="button"
            :disabled="running"
            @click="emit('quick', prompt)"
          >
            {{ prompt }}
          </button>
        </div>
      </div>

      <template v-for="message in messages" :key="message.id">
        <article class="chat-message" :class="message.role">
          <div v-if="message.quotes?.length" class="message-quotes">
            <blockquote v-for="(quote, index) in message.quotes" :key="index">
              <span>第 {{ quote.page }} 页</span>
              <p>{{ quote.text }}</p>
            </blockquote>
          </div>
          <div
            v-if="message.role === 'assistant'"
            class="markdown-body"
            @click="handleMessageClick"
            v-html="renderMarkdown(message.content)"
          ></div>
          <p v-else class="user-message-text">{{ message.content }}</p>
          <span v-if="message.coverageLabel" class="message-coverage">
            <ShieldCheck :size="12" aria-hidden="true" />
            {{ message.coverageLabel }}
          </span>
        </article>
      </template>

      <div v-if="running" class="assistant-typing" role="status">
        <LoaderCircle :size="16" class="spin" aria-hidden="true" />
        <span>正在阅读全文并组织回答…</span>
      </div>
    </div>

    <footer class="chat-composer">
      <div v-if="quotes.length" class="quote-chips">
        <div v-for="(quote, index) in quotes" :key="`${quote.page}-${index}`" class="quote-chip">
          <span>第 {{ quote.page }} 页</span>
          <p>{{ quote.text }}</p>
          <button
            type="button"
            aria-label="移除引用"
            title="移除引用"
            @click="emit('remove-quote', index)"
          >
            <X :size="14" />
          </button>
        </div>
      </div>
      <div class="chat-input-box">
        <label class="sr-only" for="paper-chat-input">基于论文全文提问</label>
        <textarea
          id="paper-chat-input"
          ref="inputElement"
          v-model="input"
          rows="2"
          placeholder="基于论文全文提问…"
          :disabled="!paper || running"
          @keydown.ctrl.enter.prevent="handleSubmit()"
          @keydown.meta.enter.prevent="handleSubmit()"
        ></textarea>
        <div class="chat-input-footer">
          <span>{{ paper?.pageCount ? `${paper.pageCount} 页上下文` : "等待 PDF" }}</span>
          <button
            class="chat-send"
            type="button"
            :disabled="!canSend"
            aria-label="发送问题"
            title="发送问题"
            @click="handleSubmit()"
          >
            <LoaderCircle v-if="running" :size="17" class="spin" />
            <ArrowUp v-else :size="18" />
          </button>
        </div>
      </div>
    </footer>
  </section>
</template>

<style scoped>
.paper-chat {
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  grid-template-rows: 58px minmax(0, 1fr) auto;
  width: 100%;
  max-width: 100%;
  min-width: 0;
  min-height: 0;
  overflow: hidden;
  background: #202020;
}

.chat-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  width: 100%;
  max-width: 100%;
  min-width: 0;
  padding: 0 13px 0 15px;
  overflow: hidden;
  border-bottom: 1px solid #343434;
  background: #242424;
}

.chat-heading {
  display: flex;
  flex: 1 1 0;
  align-items: center;
  gap: 9px;
  min-width: 0;
  overflow: hidden;
  color: #9eb1f6;
}

.chat-heading > div {
  display: flex;
  flex-direction: column;
  min-width: 0;
  overflow: hidden;
}

.chat-heading strong {
  display: block;
  max-width: 100%;
  overflow: hidden;
  color: #e9e9e9;
  font-size: 13px;
  font-weight: 620;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.chat-heading span {
  display: block;
  max-width: 100%;
  margin-top: 2px;
  overflow: hidden;
  color: #909090;
  font-size: 10px;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.coverage-pill {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  flex: none;
  min-height: 25px;
  padding: 0 8px;
  border: 1px solid #3d665d;
  border-radius: 8px;
  background: #23332f;
  color: #8fd4bf;
  font-size: 11px;
  font-weight: 600;
}

.chat-messages {
  width: 100%;
  max-width: 100%;
  min-height: 0;
  min-width: 0;
  overflow: auto;
  padding: 18px 16px 24px;
}

.chat-empty {
  display: flex;
  align-items: center;
  flex-direction: column;
  width: 100%;
  max-width: 100%;
  min-height: 100%;
  min-width: 0;
  padding-top: 14vh;
  color: #9b9b9b;
  text-align: center;
}

.chat-empty-icon {
  display: grid;
  width: 52px;
  height: 52px;
  margin-bottom: 13px;
  place-items: center;
  border: 1px solid #3d424f;
  border-radius: 14px;
  background: #282b33;
  color: #a9b9f5;
}

.chat-empty strong {
  color: #d1d1d1;
  font-size: 14px;
  font-weight: 580;
}

.quick-prompts {
  display: flex;
  justify-content: center;
  flex-wrap: wrap;
  width: 100%;
  max-width: 100%;
  min-width: 0;
  gap: 7px;
  margin-top: 18px;
}

.quick-prompts button {
  min-height: 32px;
  padding: 0 11px;
  border: 1px solid #424854;
  border-radius: 9px;
  background: #292d36;
  color: #c7d1f5;
  cursor: pointer;
  font-size: 12px;
  transition:
    background-color 150ms ease,
    border-color 150ms ease;
}

.quick-prompts button:hover:not(:disabled) {
  border-color: #6179cf;
  background: #333a4c;
}

.quick-prompts button:disabled {
  cursor: wait;
  opacity: 0.5;
}

.chat-message {
  display: flex;
  align-items: flex-start;
  flex-direction: column;
  width: 100%;
  max-width: 94%;
  min-width: 0;
  margin-bottom: 18px;
  font-size: 14px;
  line-height: 1.65;
}

.chat-message.user {
  align-items: flex-end;
  width: auto;
  margin-left: auto;
}

.user-message-text {
  margin: 0;
  padding: 10px 13px;
  border-radius: 13px 13px 4px 13px;
  background: #33487d;
  color: #f1f4ff;
  overflow-wrap: anywhere;
  user-select: text;
}

.markdown-body {
  width: 100%;
  max-width: 100%;
  min-width: 0;
  color: #dadada;
  overflow-wrap: anywhere;
  user-select: text;
}

.markdown-body :deep(p) {
  margin: 0 0 10px;
}

.markdown-body :deep(h1),
.markdown-body :deep(h2),
.markdown-body :deep(h3) {
  margin: 15px 0 8px;
  color: #f0f0f0;
  font-weight: 640;
  line-height: 1.35;
}

.markdown-body :deep(h1) {
  font-size: 18px;
}

.markdown-body :deep(h2) {
  font-size: 16px;
}

.markdown-body :deep(h3) {
  font-size: 14px;
}

.markdown-body :deep(ul),
.markdown-body :deep(ol) {
  margin: 8px 0 11px;
  padding-left: 22px;
}

.markdown-body :deep(li) {
  margin: 4px 0;
}

.markdown-body :deep(a) {
  color: #91aaff;
  text-decoration: none;
}

.markdown-body :deep(a[href^="#page-"]) {
  display: inline-block;
  padding: 0 5px;
  border: 1px solid #475a96;
  border-radius: 5px;
  background: #2a3558;
  color: #b8c7ff;
  font-size: 12px;
}

.markdown-body :deep(code) {
  padding: 1px 5px;
  border-radius: 4px;
  background: #333;
  color: #dce4ff;
  font-family: ui-monospace, "Cascadia Code", Consolas, monospace;
  font-size: 12px;
}

.markdown-body :deep(pre) {
  max-width: 100%;
  overflow: auto;
  padding: 11px;
  border: 1px solid #3b3b3b;
  border-radius: 8px;
  background: #181818;
}

.markdown-body :deep(pre code) {
  padding: 0;
  background: transparent;
}

.markdown-body :deep(blockquote) {
  margin: 9px 0;
  padding: 3px 11px;
  border-left: 3px solid #607bdd;
  color: #b9b9b9;
}

.message-quotes {
  display: grid;
  gap: 5px;
  width: 100%;
  margin-bottom: 7px;
}

.message-quotes blockquote {
  margin: 0;
  padding: 7px 9px;
  border-left: 2px solid #6680df;
  border-radius: 0 7px 7px 0;
  background: #282d3b;
  color: #b8c2e7;
}

.message-quotes span {
  font-size: 10px;
  font-weight: 650;
}

.message-quotes p {
  margin: 3px 0 0;
  font-size: 12px;
  line-height: 1.45;
}

.message-coverage {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  margin-top: 8px;
  color: #7e9b92;
  font-size: 10px;
}

.assistant-typing {
  display: inline-flex;
  align-items: center;
  gap: 8px;
  color: #a6b5ef;
  font-size: 12px;
}

.chat-composer {
  width: 100%;
  max-width: 100%;
  min-width: 0;
  padding: 10px 12px 13px;
  border-top: 1px solid #343434;
  background: #242424;
}

.quote-chips {
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  gap: 5px;
  width: 100%;
  max-width: 100%;
  max-height: 128px;
  margin-bottom: 7px;
  overflow: auto;
}

.quote-chip {
  display: grid;
  grid-template-columns: auto minmax(0, 1fr) 26px;
  align-items: center;
  gap: 8px;
  min-height: 34px;
  padding: 4px 5px 4px 9px;
  border: 1px solid #414d73;
  border-radius: 8px;
  background: #292f40;
  color: #bdc9f5;
}

.quote-chip span {
  font-size: 10px;
  font-weight: 650;
}

.quote-chip p {
  overflow: hidden;
  margin: 0;
  color: #aeb5cf;
  font-size: 11px;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.quote-chip button {
  display: grid;
  width: 26px;
  height: 26px;
  padding: 0;
  place-items: center;
  border: 0;
  border-radius: 6px;
  background: transparent;
  color: #99a4c8;
  cursor: pointer;
}

.quote-chip button:hover {
  background: #3a4565;
  color: #fff;
}

.chat-input-box {
  width: 100%;
  max-width: 100%;
  min-width: 0;
  border: 1px solid #444;
  border-radius: 13px;
  background: #2d2d2d;
  transition: border-color 150ms ease;
}

.chat-input-box:focus-within {
  border-color: #5e79de;
}

.chat-input-box textarea {
  display: block;
  width: 100%;
  min-height: 58px;
  max-height: 150px;
  resize: vertical;
  padding: 11px 12px 4px;
  border: 0;
  outline: 0;
  background: transparent;
  color: #ececec;
  font-size: 13px;
  line-height: 1.5;
  user-select: text;
}

.chat-input-box textarea::placeholder {
  color: #888;
}

.chat-input-box textarea:disabled {
  cursor: not-allowed;
  opacity: 0.55;
}

.chat-input-footer {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 3px 7px 7px 11px;
}

.chat-input-footer span {
  color: #858585;
  font-size: 10px;
}

.chat-send {
  display: grid;
  width: 32px;
  height: 32px;
  padding: 0;
  place-items: center;
  border: 0;
  border-radius: 50%;
  background: #456be1;
  color: #fff;
  cursor: pointer;
}

.chat-send:hover:not(:disabled) {
  background: #5a7df0;
}

.chat-send:disabled {
  cursor: not-allowed;
  opacity: 0.45;
}

.spin {
  animation: spin 0.9s linear infinite;
}

@keyframes spin {
  to {
    transform: rotate(360deg);
  }
}
</style>
