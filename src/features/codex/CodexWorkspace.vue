<script setup lang="ts">
import { computed, nextTick, onMounted, ref, watch } from "vue";
import type { ApprovalItem, ActivityGroup } from "./permissions";
import TurnActivity from "./TurnActivity.vue";
import { LoaderCircle } from "lucide-vue-next";
interface CodexEvent {
  run?: string;
  activity?: ActivityGroup;
  id: number;
  kind: "user" | "assistant" | "progress" | "system" | "complete" | "error";
  message: string;
  time: string;
}

const props = defineProps<{
  approvals: ApprovalItem[];
  events: CodexEvent[];
  running: boolean;

  statusText: string;
}>();

// Show transient Codex stages once in the live status. The session retains the raw events.
const stages = new Map([
  ["Codex · reasoning", "正在分析…"],
  ["Codex · commandExecution", "正在执行命令…"],
  ["Codex · fileChange", "正在修改文件…"],
  ["Codex · mcpToolCall", "正在调用工具…"],
  ["Codex · dynamicToolCall", "正在调用工具…"],
  ["Codex · imageGeneration", "正在生成图片…"],
  ["Codex · webSearch", "正在搜索…"],
  ["Codex · agentMessage", "正在回复…"],
]);
const messages = computed(() =>
  props.events.filter(
    (event) =>
      event.kind !== "progress" || event.run || !stages.has(event.message),
  ),
);
const emit = defineEmits<{ decide: [a: ApprovalItem, accepted: boolean] }>();
const stream = ref<HTMLElement>();
let following = true;
function trackScroll() {
  const el = stream.value;
  if (el) following = el.scrollHeight - el.clientHeight - el.scrollTop < 48;
}
function reveal() {
  nextTick(() => {
    if (stream.value) stream.value.scrollTop = stream.value.scrollHeight;
  });
}
watch(
  () => props.events,
  () => {
    following = true;
    reveal();
  },
);
watch(
  () => [
    props.events.length,
    props.events[props.events.length - 1]?.message,
    props.approvals.length,
  ],
  () => {
    if (following || props.events[props.events.length - 1]?.kind === "user")
      reveal();
  },
);
onMounted(reveal);
defineExpose({ reveal });
</script>

<template>
  <section class="codex-workspace" aria-label="Agent">
    <svg
      class="codex-halftone"
      :class="{ subtle: events.length > 0 }"
      viewBox="0 0 900 460"
      aria-hidden="true"
    >
      <defs>
        <pattern
          id="codex-dot-grid"
          width="10"
          height="10"
          patternUnits="userSpaceOnUse"
        >
          <circle cx="5" cy="5" r="1.55" fill="currentColor" />
        </pattern>
        <mask id="codex-mark-mask">
          <rect width="900" height="460" fill="black" />
          <rect
            x="333"
            y="40"
            width="234"
            height="234"
            rx="56"
            fill="none"
            stroke="white"
            stroke-width="34"
          />
          <rect x="402" y="109" width="96" height="96" rx="22" fill="white" />
        </mask>
      </defs>
      <ellipse
        cx="450"
        cy="220"
        rx="360"
        ry="176"
        fill="url(#codex-dot-grid)"
        opacity="0.13"
      />
      <rect
        x="60"
        y="15"
        width="780"
        height="420"
        fill="url(#codex-dot-grid)"
        mask="url(#codex-mark-mask)"
        opacity="0.64"
      />
    </svg>

    <section v-if="!events.length && !approvals.length" class="codex-welcome">
      <slot name="starters"><h1>想让 Agent 做什么？</h1></slot>
    </section>

    <div
      v-else
      ref="stream"
      @scroll="trackScroll"
      class="codex-event-stream"
      aria-live="polite"
    >
      <div class="codex-stream-inner">
        <template v-for="event in messages" :key="event.id">
          <article v-if="event.kind === 'user'" class="codex-message user">
            <span>你</span>
            <p>{{ event.message }}</p>
          </article>
          <article
            v-else-if="event.kind === 'assistant'"
            class="codex-message assistant"
          >
            <span>Agent</span>
            <p>{{ event.message }}</p>
          </article>
          <TurnActivity v-else-if="event.activity" :group="event.activity" />
          <div
            v-else-if="event.kind !== 'complete'"
            class="codex-log-line"
            :class="event.kind"
          >
            <time>{{ event.time }}</time>
            <span>{{ event.message }}</span>
          </div>
          <slot v-if="event.run" name="results" :run="event.run" />
        </template>
        <article
          class="approval-card"
          v-for="approval in approvals"
          :key="approval.requestId"
        >
          <strong>请求批准</strong>
          <p>{{ approval.humanSummary }}</p>
          <footer>
            <button
              :disabled="approval.busy"
              @click="emit('decide', approval, false)"
            >
              拒绝
            </button>
            <button
              class="approve"
              :disabled="approval.busy"
              @click="emit('decide', approval, true)"
            >
              允许
            </button>
          </footer>
        </article>
        <div
          v-if="running && !approvals.length"
          class="codex-running"
          role="status"
        >
          <LoaderCircle :size="14" class="spin" aria-hidden="true" />
          <span>{{ stages.get(statusText) || statusText || "Agent" }}</span>
        </div>
      </div>
    </div>

    <footer class="codex-composer-dock">
      <div class="codex-prompt-stack">
        <slot />
      </div>
    </footer>
  </section>
</template>

<style scoped>
.codex-workspace {
  display: flex;
  flex-direction: column;
  container-type: inline-size;
  position: relative;
  width: 100%;
  height: 100%;
  min-width: 0;
  min-height: 0;
  overflow: hidden;
  background: var(--bg, #1e1e1e);
}

.codex-halftone {
  position: absolute;
  z-index: 0;
  top: clamp(32px, 8vh, 96px);
  left: 50%;
  width: min(900px, 72vw);
  height: auto;
  color: var(--text-subtle, #777);
  pointer-events: none;
  transform: translateX(-50%);
  transition: opacity 220ms ease;
}

.codex-halftone.subtle {
  opacity: 0.2;
}

.codex-welcome {
  position: relative;
  flex: 1;
  min-height: 0;
  z-index: 1;
  inset: 0;
  display: flex;
  align-items: flex-end;
  justify-content: center;
  padding: 0 32px 26px;
  text-align: center;
  pointer-events: none;
}

.codex-welcome h1 {
  max-width: 760px;
  margin: 0;
  color: var(--text, #f4f4f4);
  font-size: clamp(32px, 3vw, 44px);
  font-weight: 650;
  line-height: 1.25;
  text-wrap: balance;
}

.codex-event-stream {
  position: relative;
  z-index: 1;
  width: 100%;
  height: 100%;
  min-width: 0;
  overflow: auto;
  flex: 1;
  min-height: 0;
  padding: 24px 44px;
}

.codex-stream-inner {
  width: min(860px, 100%);
  margin: 0 auto;
}

.codex-message {
  margin-bottom: 24px;
}

.codex-message > span {
  display: block;
  margin-bottom: 7px;
  color: var(--text-subtle, #8b8b8b);
  font-size: 11px;
  font-weight: 650;
}

.codex-message p {
  margin: 0;
  color: var(--text, #ededed);
  font-size: 14px;
  line-height: 1.7;
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  user-select: text;
}

.codex-message.user p {
  display: inline-block;
  max-width: 92%;
  padding: 11px 14px;
  border: 1px solid var(--app-border-strong, #444);
  border-radius: 10px;
  background: var(--surface, #292929);
}

.codex-message.assistant p {
  max-width: 100%;
  padding: 0 2px;
}

.codex-log-line {
  display: grid;
  grid-template-columns: 46px minmax(0, 1fr);
  gap: 10px;
  margin: 4px 0;
  color: var(--text-subtle, #858585);
  font-size: 11px;
  line-height: 1.5;
}

.codex-log-line time {
  font-variant-numeric: tabular-nums;
}

.codex-log-line span {
  min-width: 0;
  overflow-wrap: anywhere;
}

.codex-log-line.error {
  color: var(--danger, #e57c70);
}

.codex-log-line.complete {
  color: var(--success, #62c3aa);
}

.codex-running {
  display: flex;
  align-items: center;
  gap: 8px;
  margin: 10px 0 18px;
  color: var(--text-subtle, #929292);
  font-size: 12px;
}

.codex-composer-dock {
  position: relative;
  z-index: 8;
  padding: 0 24px 22px;
}
@container (max-width:520px) {
  .codex-composer-dock {
    padding: 0 8px 12px;
  }
  .codex-event-stream {
    padding-inline: 12px;
  }
}
.approval-card {
  padding: 14px;
  border-radius: 12px;
  border: 1px solid var(--app-border-strong);
  background: var(--surface);
  font-size: 13px;
  margin-block: 12px;
  color: var(--text);
}
.approval-card p {
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  user-select: text;
  max-height: 240px;
  overflow: auto;
}
.approval-card footer {
  display: flex;
  gap: 8px;
  justify-content: flex-end;
}
.approval-card button {
  background: var(--surface-hover);
  padding: 7px 16px;
  border: none;
  color: inherit;
  cursor: pointer;
  border-radius: 7px;
}
.approval-card .approve {
  background: var(--brand);
  color: white;
}
.codex-prompt-stack {
  width: min(800px, 100%);
  margin: 0 auto;
  pointer-events: auto;
}

.spin {
  animation: spin 0.9s linear infinite;
}

@keyframes spin {
  to {
    transform: rotate(360deg);
  }
}

@media (max-width: 760px) {
  .codex-composer-dock {
    padding-bottom: 18px;
    padding: 0 14px;
  }

  .codex-welcome {
    padding: 0 18px 26px;
  }

  .codex-event-stream {
    padding-right: 18px;
    padding-left: 18px;
  }
}
</style>
