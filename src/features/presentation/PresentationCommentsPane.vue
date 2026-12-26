<script setup lang="ts">
import { computed, nextTick, ref } from "vue";
import {
  Check,
  LoaderCircle,
  MessageSquarePlus,
  Send,
  Trash2,
  X,
} from "lucide-vue-next";
import type { PresentationComment } from "./types";

const props = defineProps<{
  comments: PresentationComment[];
  selectedElement: {
    slideIndex: number;
    elementIndex: number;
    label: string;
    text: string;
  } | null;
  running: boolean;
  streamText: string;
  error: string;
  proposalMarkdown: string | null;
}>();

const draft = ref("");
const draftInput = ref<HTMLTextAreaElement | null>(null);
const emit = defineEmits<{
  add: [text: string];
  remove: [id: string];
  submit: [];
  apply: [];
  reject: [];
  "update:proposalMarkdown": [value: string];
}>();

const unresolved = computed(() =>
  props.comments.filter((comment) => !comment.resolved),
);

function addComment() {
  const value = draft.value.trim();
  if (!value) {
    return;
  }
  emit("add", value);
  draft.value = "";
}

function focusDraft() {
  void nextTick(() => draftInput.value?.focus());
}

defineExpose({ focusDraft });
</script>

<template>
  <section class="presentation-comments" aria-label="评论、消息与 Codex">
    <header class="comments-header">
      <slot name="drag-handle" />
      <MessageSquarePlus :size="17" aria-hidden="true" />
      <strong>评论与消息</strong>
      <span v-if="unresolved.length">{{ unresolved.length }}</span>
    </header>

    <div class="comments-scroll">
      <section class="selected-element-box">
        <template v-if="selectedElement">
          <span>
            第 {{ selectedElement.slideIndex + 1 }} 页 ·
            {{ selectedElement.label }} #{{ selectedElement.elementIndex + 1 }}
          </span>
          <p>{{ selectedElement.text || "（无文本内容）" }}</p>
        </template>
        <template v-else>
          <span>整份演示文稿</span>
          <p class="no-selection">未选择元素也可以直接发送给 Codex</p>
        </template>
        <div class="comment-input">
          <textarea
            ref="draftInput"
            v-model="draft"
            rows="3"
            :placeholder="selectedElement ? '描述希望 Codex 如何修改这个元素…' : '给 Codex 发送消息…'"
            :disabled="running || proposalMarkdown !== null"
            @keydown.ctrl.enter.prevent="addComment"
            @keydown.meta.enter.prevent="addComment"
          ></textarea>
          <button
            type="button"
            :disabled="!draft.trim() || running || proposalMarkdown !== null"
            @click="addComment"
          >
            {{ selectedElement ? "添加评论" : "添加消息" }}
          </button>
        </div>
      </section>

      <section class="comments-list" aria-label="评论列表">
        <article
          v-for="comment in comments"
          :key="comment.id"
          :class="{ resolved: comment.resolved }"
        >
          <header>
            <span v-if="comment.elementId">
              第 {{ comment.slideIndex + 1 }} 页 ·
              {{ comment.elementLabel }} #{{ (comment.elementIndex ?? 0) + 1 }}
            </span>
            <span v-else>整份演示文稿</span>
            <small v-if="comment.resolved">
              <Check :size="11" aria-hidden="true" />
              {{ comment.elementId ? "已应用" : "已回复" }}
            </small>
            <button
              v-else
              type="button"
              aria-label="删除评论"
              title="删除评论"
              :disabled="running"
              @click="emit('remove', comment.id)"
            >
              <Trash2 :size="13" />
            </button>
          </header>
          <p>{{ comment.elementText || (comment.elementId ? comment.elementLabel : "整份演示文稿") }}</p>
          <strong>{{ comment.text }}</strong>
        </article>
        <p v-if="!comments.length" class="comments-empty">还没有消息</p>
      </section>

      <p v-if="error" class="comments-error" role="alert">{{ error }}</p>

      <section v-if="running" class="codex-stream-box">
        <header>
          <LoaderCircle :size="14" class="spin" />
          Codex 正在处理
        </header>
        <pre>{{ streamText || "等待输出…" }}</pre>
      </section>

      <section v-else-if="streamText" class="codex-stream-box">
        <header>
          <Check :size="14" aria-hidden="true" />
          Codex 回复
        </header>
        <pre>{{ streamText }}</pre>
      </section>

      <section v-if="proposalMarkdown !== null" class="proposal-box">
        <header>
          <strong>修改内容</strong>
          <button type="button" aria-label="关闭" @click="emit('reject')">
            <X :size="14" />
          </button>
        </header>
        <textarea
          :value="proposalMarkdown"
          rows="12"
          spellcheck="false"
          aria-label="修改后的内容"
          @input="emit('update:proposalMarkdown', ($event.target as HTMLTextAreaElement).value)"
        ></textarea>
        <footer>
          <button type="button" :disabled="running" @click="emit('reject')">放弃</button>
          <button type="button" class="primary" :disabled="running" @click="emit('apply')">
            <Check :size="14" />
            应用修改
          </button>
        </footer>
      </section>
    </div>

    <footer v-if="proposalMarkdown === null" class="comments-footer">
      <button
        type="button"
        :disabled="running || !unresolved.length"
        @click="emit('submit')"
      >
        <LoaderCircle v-if="running" :size="15" class="spin" />
        <Send v-else :size="15" />
        {{ running ? "Codex 正在处理" : `发送给 Codex (${unresolved.length})` }}
      </button>
    </footer>
  </section>
</template>

<style scoped>
.presentation-comments {
  display: grid;
  grid-template-rows: 44px minmax(0, 1fr) auto;
  width: 100%;
  height: 100%;
  min-width: 0;
  min-height: 0;
  overflow: hidden;
  background: #1b1b1b;
  color: #dedede;
}

.comments-header {
  display: flex;
  align-items: center;
  gap: 7px;
  padding: 0 9px;
  border-bottom: 1px solid #303030;
  background: #222;
  color: #aebff2;
}

.comments-header strong {
  color: #e2e2e2;
  font-size: 12px;
}

.comments-header > span {
  margin-left: auto;
  padding: 2px 6px;
  border-radius: 999px;
  background: #3d4d7d;
  color: #dbe4ff;
  font-size: 9px;
}

.comments-scroll {
  min-height: 0;
  padding: 10px;
  overflow: auto;
}

.selected-element-box,
.codex-stream-box,
.proposal-box {
  padding: 9px;
  border: 1px solid #363945;
  border-radius: 8px;
  background: #22242a;
}

.selected-element-box > span {
  color: #9eb1ea;
  font-size: 10px;
  font-weight: 600;
}

.selected-element-box > p {
  max-height: 74px;
  margin: 6px 0 0;
  overflow: auto;
  color: #b8bcc7;
  font-size: 11px;
  line-height: 1.5;
  white-space: pre-wrap;
}

.selected-element-box .no-selection {
  color: #777;
  text-align: center;
}

.comment-input {
  display: grid;
  gap: 6px;
  margin-top: 9px;
}

.comment-input textarea,
.proposal-box textarea {
  width: 100%;
  min-width: 0;
  padding: 7px 8px;
  resize: vertical;
  border: 1px solid #3a3d47;
  border-radius: 7px;
  outline: 0;
  background: #17181d;
  color: #e4e4e4;
  font-size: 11px;
  line-height: 1.5;
}

.comment-input button {
  justify-self: end;
  height: 28px;
  padding: 0 9px;
  border: 1px solid #4d61a0;
  border-radius: 6px;
  background: #2d3d68;
  color: #dce5ff;
  cursor: pointer;
  font-size: 10px;
}

.comment-input button:disabled {
  opacity: 0.4;
}

.comments-list {
  display: grid;
  gap: 7px;
  margin-top: 10px;
}

.comments-list article {
  padding: 8px;
  border: 1px solid #333640;
  border-radius: 7px;
  background: #202126;
}

.comments-list article.resolved {
  opacity: 0.58;
}

.comments-list article header {
  display: flex;
  align-items: center;
  gap: 5px;
  color: #7f8596;
  font-size: 9px;
}

.comments-list article header span {
  flex: 1;
}

.comments-list article header small {
  display: inline-flex;
  align-items: center;
  gap: 3px;
  color: #72ad97;
}

.comments-list article header button,
.proposal-box header button {
  display: grid;
  width: 22px;
  height: 22px;
  padding: 0;
  place-items: center;
  border: 0;
  border-radius: 4px;
  background: transparent;
  color: #888;
  cursor: pointer;
}

.comments-list article > p {
  margin: 5px 0;
  overflow: hidden;
  color: #828796;
  font-size: 10px;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.comments-list article > strong {
  color: #d9d9d9;
  font-size: 11px;
  font-weight: 520;
  line-height: 1.45;
}

.comments-empty {
  margin: 22px 0;
  color: #747474;
  font-size: 11px;
  text-align: center;
}

.comments-error {
  margin: 9px 0 0;
  padding: 7px 8px;
  border: 1px solid #593c3c;
  border-radius: 7px;
  background: #2c2020;
  color: #efaaa3;
  font-size: 10px;
}

.codex-stream-box,
.proposal-box {
  display: grid;
  gap: 7px;
  margin-top: 10px;
}

.codex-stream-box header,
.proposal-box header {
  display: flex;
  align-items: center;
  gap: 6px;
  color: #aebff2;
  font-size: 10px;
}

.codex-stream-box pre {
  max-height: 180px;
  margin: 0;
  overflow: auto;
  color: #c9cfde;
  font-family: "JetBrains Mono", "Cascadia Code", Consolas, monospace;
  font-size: 10px;
  line-height: 1.5;
  white-space: pre-wrap;
}

.proposal-box header strong {
  flex: 1;
}

.proposal-box textarea {
  min-height: 180px;
  font-family: "JetBrains Mono", "Cascadia Code", Consolas, monospace;
}

.proposal-box footer {
  display: flex;
  justify-content: flex-end;
  gap: 6px;
}

.proposal-box footer button,
.comments-footer button {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 5px;
  height: 30px;
  padding: 0 10px;
  border: 1px solid #414450;
  border-radius: 7px;
  background: #2b2d34;
  color: #c8c8c8;
  cursor: pointer;
  font-size: 10px;
}

.proposal-box footer button.primary,
.comments-footer button {
  border-color: #4e67ad;
  background: #344b83;
  color: #f1f5ff;
}

.proposal-box footer button:disabled,
.comments-footer button:disabled {
  opacity: 0.4;
  cursor: not-allowed;
}

.comments-footer {
  padding: 9px;
  border-top: 1px solid #303030;
  background: #202020;
}

.comments-footer button {
  width: 100%;
  height: 34px;
  font-size: 11px;
  font-weight: 600;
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
