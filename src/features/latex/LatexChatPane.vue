<script setup lang="ts">
import { computed, nextTick, ref, watch } from "vue";
import {
  ArrowUp,
  LoaderCircle,
  MessageSquarePlus,
  MessageSquareText,
  X,
} from "lucide-vue-next";
import { marked } from "marked";
import DOMPurify from "dompurify";

interface LatexChatMessage {
  id: number;
  role: "user" | "assistant";
  content: string;
}

const props = defineProps<{
  projectName: string;
  messages: LatexChatMessage[];
  running: boolean;
  statusText?: string;
}>();

const input = defineModel<string>("input", { default: "" });
const emit = defineEmits<{
  send: [];
  reset: [];
  close: [];
}>();

const inputElement = ref<HTMLTextAreaElement | null>(null);
const messageList = ref<HTMLDivElement | null>(null);
const canSend = computed(
  () => !props.running && input.value.trim().length > 0,
);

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

function submit() {
  if (props.running) {
    return;
  }
  if (!input.value.trim()) {
    return;
  }
  emit("send");
}

function focusInput() {
  void nextTick(() => inputElement.value?.focus());
}

watch(
  () => props.messages.map((message) => `${message.id}:${message.content.length}`).join("|"),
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
  <section class="latex-chat" aria-label="论文写作对话">
    <header class="writing-chat-header">
      <slot name="drag-handle" />
      <div class="writing-chat-heading">
        <MessageSquareText :size="18" aria-hidden="true" />
        <div>
          <strong :title="projectName">{{ projectName || "论文项目" }}</strong>
          <span>Agent</span>
        </div>
      </div>
      <button
        type="button"
        class="writing-chat-action"
        :disabled="running || !messages.length"
        aria-label="新建对话"
        title="新建对话"
        @click="emit('reset')"
      >
        <MessageSquarePlus :size="15" aria-hidden="true" />
      </button>
      <button
        type="button"
        class="writing-chat-close"
        aria-label="关闭对话"
        title="关闭对话"
        @click="emit('close')"
      >
        <X :size="15" aria-hidden="true" />
      </button>
    </header>

    <div ref="messageList" class="writing-chat-messages" aria-live="polite">
      <div v-if="!messages.length" class="writing-chat-empty">
        <div class="writing-chat-empty-icon">
          <MessageSquareText :size="26" aria-hidden="true" />
        </div>
        <strong>开始对话</strong>
      </div>

      <article
        v-for="message in messages"
        :key="message.id"
        class="writing-chat-message"
        :class="message.role"
      >
        <span>{{ message.role === "user" ? "You" : "Agent" }}</span>
        <div
          v-if="message.role === 'assistant'"
          class="writing-chat-markdown"
          v-html="renderMarkdown(message.content)"
        ></div>
        <p v-else>{{ message.content }}</p>
      </article>

      <div v-if="running" class="writing-chat-running" role="status">
        <LoaderCircle :size="15" class="spin" aria-hidden="true" />
        <span>{{ statusText || "Agent 正在运行…" }}</span>
      </div>
    </div>

    <footer class="writing-chat-composer">
      <div class="writing-chat-input-box">
        <textarea
          ref="inputElement"
          v-model="input"
          rows="2"
          aria-label="论文写作对话输入"
          placeholder="输入你的需求…"
          :disabled="running"
          @keydown.ctrl.enter.prevent="submit()"
          @keydown.meta.enter.prevent="submit()"
        ></textarea>
        <div class="writing-chat-input-footer">
          <span>Agent</span>
          <button
            type="button"
            :disabled="!canSend"
            aria-label="发送对话"
            title="发送"
            @click="submit()"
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
.latex-chat {
  position: relative;
  display: grid;
  grid-template-rows: 46px minmax(0, 1fr) auto;
  width: 100%;
  height: 100%;
  min-width: 0;
  min-height: 0;
  overflow: hidden;
  background: var(--surface);
  color: var(--text);
}

.writing-chat-header {
  position: relative;
  display: flex;
  align-items: center;
  gap: 8px;
  min-width: 0;
  padding: 0 8px;
  border-bottom: 1px solid var(--app-border);
  background: var(--surface);
}

.writing-chat-heading {
  display: flex;
  align-items: center;
  gap: 8px;
  flex: 1;
  min-width: 0;
  color: var(--focus);
}

.writing-chat-heading > div {
  display: grid;
  min-width: 0;
}

.writing-chat-heading strong,
.writing-chat-heading span {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.writing-chat-heading strong {
  color: var(--text);
  font-size: 12px;
  font-weight: 600;
}

.writing-chat-heading span {
  color: var(--text-subtle);
  font-size: 9px;
}

.writing-chat-action,
.writing-chat-close {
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

.writing-chat-action:hover:not(:disabled),
.writing-chat-close:hover {
  background: var(--surface-hover);
  color: var(--text);
}

.writing-chat-action:disabled {
  opacity: 0.35;
  cursor: not-allowed;
}

.writing-chat-messages {
  min-height: 0;
  padding: 18px 18px 140px;
  overflow: auto;
}

.writing-chat-empty {
  display: flex;
  align-items: center;
  flex-direction: column;
  gap: 9px;
  padding-top: min(18vh, 140px);
  color: var(--text-subtle);
  text-align: center;
}

.writing-chat-empty-icon {
  display: grid;
  width: 52px;
  height: 52px;
  place-items: center;
  border: 1px solid var(--app-border-strong);
  border-radius: 13px;
  background: var(--tint);
  color: var(--focus);
}

.writing-chat-empty strong {
  color: var(--text-muted);
  font-size: 13px;
}

.writing-chat-message {
  margin-bottom: 18px;
}

.writing-chat-message > span {
  display: block;
  margin-bottom: 6px;
  color: var(--focus);
  font-size: 10px;
  font-weight: 650;
}

.writing-chat-message p,
.writing-chat-markdown {
  margin: 0;
  color: var(--text);
  font-size: 13px;
  line-height: 1.65;
  overflow-wrap: anywhere;
}

.writing-chat-message.user p {
  display: inline-block;
  max-width: 92%;
  padding: 9px 11px;
  border: 1px solid var(--app-border-strong);
  border-radius: 9px;
  background: var(--surface-strong);
  white-space: pre-wrap;
}

.writing-chat-markdown :deep(p) {
  margin: 0 0 9px;
}

.writing-chat-markdown :deep(pre) {
  padding: 9px;
  overflow: auto;
  border: 1px solid var(--app-border-strong);
  border-radius: 7px;
  background: var(--surface);
  font-size: 11px;
}

.writing-chat-markdown :deep(code) {
  font-family: "JetBrains Mono", "Cascadia Code", Consolas, monospace;
}

.writing-chat-running {
  display: flex;
  align-items: center;
  gap: 7px;
  color: var(--focus);
  font-size: 11px;
}

.writing-chat-composer {
  position: absolute;
  right: 0;
  bottom: 0;
  left: 0;
  padding: 14px 12px 12px;
  background: linear-gradient(transparent, var(--surface) 28%);
}

.writing-chat-input-box {
  overflow: hidden;
  border: 1px solid var(--app-border-strong);
  border-radius: 11px;
  background: var(--surface-strong);
  box-shadow: 0 10px 26px rgb(0 0 0 / 24%);
}

.writing-chat-input-box:focus-within {
  border-color: var(--focus);
}

.writing-chat-input-box textarea {
  display: block;
  width: 100%;
  min-height: 58px;
  max-height: 150px;
  padding: 10px 11px 4px;
  resize: none;
  border: 0;
  outline: 0;
  background: transparent;
  color: var(--text);
  font-size: 12px;
  line-height: 1.5;
}

.writing-chat-input-footer {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 3px 7px 7px 11px;
}

.writing-chat-input-footer span {
  color: var(--text-subtle);
  font-size: 9px;
}

.writing-chat-input-footer button {
  display: grid;
  width: 31px;
  height: 31px;
  padding: 0;
  place-items: center;
  border: 0;
  border-radius: 50%;
  background: #4568d8;
  color: #fff;
  cursor: pointer;
}

.writing-chat-input-footer button:disabled {
  opacity: 0.35;
  cursor: not-allowed;
}

.spin {
  animation: spin 0.9s linear infinite;
}

@keyframes spin {
  to {
    transform: rotate(360deg);
  }
}

@media (max-width: 700px) {
  .writing-chat-messages {
    padding-right: 10px;
    padding-left: 10px;
  }
}

@media (prefers-reduced-motion: reduce) {
  .spin {
    animation-duration: 0.01ms !important;
  }
}
</style>
