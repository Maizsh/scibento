<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from "vue";
import { open } from "@tauri-apps/plugin-dialog";
import {
  ArrowUp,
  ChevronDown,
  FolderOpen,
  LoaderCircle,
  Monitor,
  Plus,
  ShieldCheck,
  SquareTerminal,
  X,
} from "lucide-vue-next";

interface CodexEvent {
  id: number;
  kind: "user" | "assistant" | "progress" | "system" | "complete" | "error";
  message: string;
  time: string;
}

type CodexPermissionMode =
  | "default"
  | "read-only"
  | "workspace"
  | "danger-full-access";

const props = defineProps<{
  prompt: string;
  permissionMode: CodexPermissionMode;
  projectPath: string;
  events: CodexEvent[];
  running: boolean;
  statusText: string;
}>();

const emit = defineEmits<{
  "update:prompt": [value: string];
  "update:permissionMode": [value: CodexPermissionMode];
  "update:projectPath": [value: string];
  "new-session": [];
  submit: [];
  error: [message: string];
}>();

const input = ref<HTMLTextAreaElement | null>(null);
const stream = ref<HTMLDivElement | null>(null);
const quickMenuRoot = ref<HTMLDivElement | null>(null);
const quickMenuOpen = ref(false);

const permissionDescription = computed(() => {
  switch (props.permissionMode) {
    case "read-only":
      return "原生只读模式：可读取项目，不能修改文件或执行受限操作";
    case "workspace":
      return "原生工作区模式：允许在当前项目工作区内修改，敏感操作请求审批";
    case "danger-full-access":
      return "原生完全访问：不启用沙箱且不请求审批，请仅在可信项目中谨慎使用";
    default:
      return "使用 Codex 自身 config.toml 中的默认权限设置";
  }
});

const projectLabel = computed(() => {
  if (!props.projectPath) {
    return "选择项目";
  }
  const segments = props.projectPath.split(/[\\/]/).filter(Boolean);
  return segments[segments.length - 1] ?? props.projectPath;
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
  return "无法选择项目目录";
}

function resizeInput() {
  const element = input.value;
  if (!element) {
    return;
  }
  element.style.height = "auto";
  element.style.height = `${Math.min(160, Math.max(44, element.scrollHeight))}px`;
}

function scrollToBottom() {
  void nextTick(() => {
    if (stream.value) {
      stream.value.scrollTop = stream.value.scrollHeight;
    }
  });
}

function focus() {
  void nextTick(() => input.value?.focus());
  resizeInput();
}

function submit() {
  if (props.running || !props.prompt.trim()) {
    return;
  }
  quickMenuOpen.value = false;
  emit("submit");
  void nextTick(resizeInput);
}

function handleInput(event: Event) {
  emit("update:prompt", (event.target as HTMLTextAreaElement).value);
  resizeInput();
}

function handlePermissionChange(event: Event) {
  emit(
    "update:permissionMode",
    (event.target as HTMLSelectElement).value as CodexPermissionMode,
  );
}

async function chooseProject() {
  quickMenuOpen.value = false;
  try {
    const selected = await open({
      directory: true,
      multiple: false,
      title: "选择 Codex 项目目录",
    });
    const path = Array.isArray(selected) ? selected[0] : selected;
    if (typeof path === "string" && path) {
      emit("update:projectPath", path);
    }
  } catch (error) {
    emit("error", errorMessage(error));
  }
}

function clearProject() {
  quickMenuOpen.value = false;
  emit("update:projectPath", "");
}

function newSession() {
  quickMenuOpen.value = false;
  emit("new-session");
}

function handleDocumentPointerDown(event: PointerEvent) {
  if (
    quickMenuOpen.value &&
    !quickMenuRoot.value?.contains(event.target as Node)
  ) {
    quickMenuOpen.value = false;
  }
}

watch(
  () => props.prompt,
  () => void nextTick(resizeInput),
);

watch(
  () => [props.events, props.events.length, props.running] as const,
  scrollToBottom,
);

onMounted(() => {
  document.addEventListener("pointerdown", handleDocumentPointerDown);
  resizeInput();
  focus();
});

onUnmounted(() => {
  document.removeEventListener("pointerdown", handleDocumentPointerDown);
});

defineExpose({ focus });
</script>

<template>
  <section class="codex-workspace" aria-label="Codex">
    <svg
      class="codex-halftone"
      :class="{ subtle: events.length > 0 }"
      viewBox="0 0 900 460"
      aria-hidden="true"
    >
      <defs>
        <pattern id="codex-dot-grid" width="10" height="10" patternUnits="userSpaceOnUse">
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
      <ellipse cx="450" cy="220" rx="360" ry="176" fill="url(#codex-dot-grid)" opacity="0.13" />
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

    <section v-if="!events.length" class="codex-welcome">
      <h1>想让 Codex 做什么？</h1>
    </section>

    <div v-else ref="stream" class="codex-event-stream" aria-live="polite">
      <div class="codex-stream-inner">
        <template v-for="event in events" :key="event.id">
          <article v-if="event.kind === 'user'" class="codex-message user">
            <span>You</span>
            <p>{{ event.message }}</p>
          </article>
          <article
            v-else-if="event.kind === 'assistant'"
            class="codex-message assistant"
          >
            <span>Codex</span>
            <p>{{ event.message }}</p>
          </article>
          <div v-else class="codex-log-line" :class="event.kind">
            <time>{{ event.time }}</time>
            <span>{{ event.message }}</span>
          </div>
        </template>
        <div v-if="running" class="codex-running" role="status">
          <LoaderCircle :size="14" class="spin" aria-hidden="true" />
          <span>{{ statusText || "Codex" }}</span>
        </div>
      </div>
    </div>

    <footer class="codex-composer-dock">
      <div class="codex-prompt-stack">
        <div class="codex-context-tray">
          <span class="codex-context-chip machine">
            <Monitor :size="18" aria-hidden="true" />
            <span>此计算机</span>
          </span>
          <button
            class="codex-context-chip project"
            type="button"
            :title="projectPath || '选择 Codex 项目目录'"
            :disabled="running"
            @click="chooseProject"
          >
            <FolderOpen :size="18" aria-hidden="true" />
            <span>{{ projectLabel }}</span>
            <ChevronDown :size="15" aria-hidden="true" />
          </button>
          <button
            v-if="projectPath"
            class="clear-project"
            type="button"
            aria-label="清除项目选择"
            title="清除项目"
            :disabled="running"
            @click="clearProject"
          >
            <X :size="14" aria-hidden="true" />
          </button>
          <label
            class="codex-permission-chip"
            :class="{ danger: permissionMode === 'danger-full-access' }"
            :title="permissionDescription"
          >
            <ShieldCheck :size="17" aria-hidden="true" />
            <select
              :value="permissionMode"
              aria-label="Codex 权限"
              :disabled="running"
              @change="handlePermissionChange"
            >
              <option value="default">Codex 默认</option>
              <option value="read-only">只读</option>
              <option value="workspace">工作区</option>
              <option value="danger-full-access">完全访问</option>
            </select>
            <ChevronDown :size="14" aria-hidden="true" />
          </label>
          <span v-if="running" class="codex-tray-working">
            <LoaderCircle :size="14" class="spin" aria-hidden="true" />
            {{ statusText }}
          </span>
        </div>

        <div class="codex-composer-box">
          <textarea
            ref="input"
            :value="prompt"
            rows="1"
            aria-label="Codex 输入"
            placeholder="输入你的需求…"
            :disabled="running"
            @input="handleInput"
            @focus="quickMenuOpen = false"
            @keydown.enter.exact.prevent="submit"
            @keydown.ctrl.enter.prevent="submit"
            @keydown.meta.enter.prevent="submit"
          ></textarea>

          <div class="codex-composer-footer">
            <div class="codex-composer-left">
              <div ref="quickMenuRoot" class="codex-quick-menu-wrap">
                <button
                  class="codex-composer-icon"
                  type="button"
                  aria-label="更多操作"
                  title="更多操作"
                  :aria-expanded="quickMenuOpen"
                  :disabled="running"
                  @click="quickMenuOpen = !quickMenuOpen"
                >
                  <Plus :size="22" aria-hidden="true" />
                </button>
                <div v-if="quickMenuOpen" class="codex-quick-menu" role="menu">
                  <button type="button" role="menuitem" @click="newSession">
                    <Plus :size="16" aria-hidden="true" />
                    <span>新建会话</span>
                    <kbd>Ctrl N</kbd>
                  </button>
                  <button type="button" role="menuitem" @click="chooseProject">
                    <FolderOpen :size="16" aria-hidden="true" />
                    <span>{{ projectPath ? "切换项目" : "选择项目" }}</span>
                  </button>
                  <button
                    v-if="projectPath"
                    type="button"
                    role="menuitem"
                    @click="clearProject"
                  >
                    <X :size="16" aria-hidden="true" />
                    <span>清除项目</span>
                  </button>
                </div>
              </div>

              <span class="codex-native-label">
                <SquareTerminal :size="17" aria-hidden="true" />
                Codex
              </span>
            </div>

            <div class="codex-composer-right">
              <span class="codex-send-label">
                {{ running ? "Codex 正在运行" : "交给 Codex" }}
              </span>
              <button
                class="codex-send-button"
                type="button"
                :disabled="running || !prompt.trim()"
                aria-label="发送给 Codex"
                title="发送"
                @click="submit"
              >
                <LoaderCircle v-if="running" :size="20" class="spin" aria-hidden="true" />
                <ArrowUp v-else :size="21" aria-hidden="true" />
              </button>
            </div>
          </div>
        </div>
      </div>
    </footer>
  </section>
</template>

<style scoped>
.codex-workspace {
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
  position: absolute;
  z-index: 1;
  inset: 0;
  display: flex;
  align-items: flex-end;
  justify-content: center;
  padding: 0 32px clamp(230px, 31vh, 315px);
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
  padding: 24px 44px 230px;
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
  position: absolute;
  z-index: 8;
  right: 0;
  bottom: 30px;
  left: 0;
  padding: 0 28px;
  pointer-events: none;
}

.codex-prompt-stack {
  width: min(800px, 100%);
  margin: 0 auto;
  pointer-events: auto;
}

.codex-context-tray {
  position: relative;
  z-index: 0;
  display: flex;
  align-items: center;
  gap: 8px;
  width: calc(100% - 34px);
  min-height: 40px;
  margin: 0 auto -8px;
  padding: 0 18px 8px;
  border: 1px solid var(--app-border, #3a3a3a);
  border-bottom: 0;
  border-radius: 18px 18px 0 0;
  background: var(--surface, #292929);
}

.codex-context-chip {
  display: inline-flex;
  align-items: center;
  gap: 8px;
  min-width: 0;
  min-height: 32px;
  padding: 0 9px;
  border: 0;
  border-radius: 9px;
  background: transparent;
  color: var(--text, #d6d6d6);
  font-size: 14px;
  font-weight: 520;
}

button.codex-context-chip {
  max-width: 280px;
  cursor: pointer;
  transition: background-color 150ms ease;
}

button.codex-context-chip:hover:not(:disabled) {
  background: var(--surface-hover, #353535);
}

button.codex-context-chip:disabled {
  cursor: wait;
  opacity: 0.55;
}

.codex-context-chip span {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.codex-context-chip svg:last-child {
  flex: none;
  color: var(--text-subtle, #9c9c9c);
}

.clear-project {
  display: grid;
  flex: none;
  width: 26px;
  height: 26px;
  padding: 0;
  place-items: center;
  border: 0;
  border-radius: 7px;
  background: transparent;
  color: var(--text-subtle, #8c8c8c);
  cursor: pointer;
}

.clear-project:hover:not(:disabled) {
  background: var(--surface-hover, #353535);
  color: var(--text, #fff);
}

.codex-permission-chip {
  position: relative;
  display: inline-flex;
  align-items: center;
  gap: 5px;
  flex: none;
  height: 32px;
  padding: 0 8px;
  border: 1px solid var(--app-border-strong, #454545);
  border-radius: 9px;
  background: var(--surface-hover, #323232);
  color: var(--text, #d9d9d9);
}

.codex-permission-chip > svg:first-child {
  flex: none;
  color: #9db2f0;
}

.codex-permission-chip > svg:last-child {
  flex: none;
  color: var(--text-subtle, #8e8e8e);
  pointer-events: none;
}

.codex-permission-chip select {
  max-width: 112px;
  height: 28px;
  padding: 0 2px;
  border: 0;
  outline: 0;
  appearance: none;
  background: transparent;
  color: inherit;
  cursor: pointer;
  font-size: 12px;
  font-weight: 540;
}

.codex-permission-chip select:disabled {
  cursor: wait;
  opacity: 0.55;
}

.codex-permission-chip select option {
  background: #292929;
  color: #e4e4e4;
}

.codex-permission-chip.danger {
  border-color: #6e4542;
  background: #3a2928;
  color: #f0b3ad;
}

.codex-permission-chip.danger > svg:first-child {
  color: #e88c83;
}

.codex-tray-working {
  display: inline-flex;
  align-items: center;
  gap: 7px;
  min-width: 0;
  margin-left: auto;
  overflow: hidden;
  color: #aebcf4;
  font-size: 12px;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.codex-composer-box {
  position: relative;
  z-index: 1;
  border: 1px solid var(--app-border-strong, #4a4a4a);
  border-radius: 17px;
  background: var(--surface, #2d2d2d);
  box-shadow: 0 16px 38px rgb(0 0 0 / 28%);
  transition:
    border-color 150ms ease,
    box-shadow 150ms ease;
}

.codex-composer-box:focus-within {
  border-color: #627ce1;
  box-shadow:
    0 0 0 3px rgb(68 107 228 / 13%),
    0 16px 38px rgb(0 0 0 / 32%);
}

.codex-composer-box textarea {
  display: block;
  width: 100%;
  min-height: 44px;
  max-height: 160px;
  resize: none;
  padding: 14px 16px 5px;
  border: 0;
  outline: 0;
  background: transparent;
  color: var(--text, #ededed);
  font-size: 14px;
  line-height: 1.55;
  overflow-y: auto;
  user-select: text;
}

.codex-composer-box textarea::placeholder {
  color: var(--text-subtle, #838383);
}

.codex-composer-box textarea:disabled {
  cursor: not-allowed;
  opacity: 0.58;
}

.codex-composer-footer {
  display: flex;
  align-items: center;
  justify-content: space-between;
  min-height: 42px;
  padding: 2px 7px 7px 8px;
}

.codex-composer-left,
.codex-composer-right {
  display: flex;
  align-items: center;
  gap: 7px;
  min-width: 0;
}

.codex-composer-icon {
  display: grid;
  width: 34px;
  height: 34px;
  padding: 0;
  place-items: center;
  border: 0;
  border-radius: 9px;
  background: transparent;
  color: var(--text-muted, #aaa);
  cursor: pointer;
}

.codex-composer-icon:hover:not(:disabled) {
  background: var(--surface-hover, #3a3a3a);
  color: var(--text, #fff);
}

.codex-composer-icon:disabled {
  cursor: wait;
  opacity: 0.45;
}

.codex-native-label {
  display: inline-flex;
  align-items: center;
  gap: 7px;
  color: var(--text-muted, #c0c0c0);
  font-size: 13px;
  font-weight: 520;
}

.codex-quick-menu-wrap {
  position: relative;
}

.codex-quick-menu {
  position: absolute;
  z-index: 30;
  bottom: calc(100% + 10px);
  left: 0;
  display: grid;
  gap: 3px;
  width: 210px;
  padding: 6px;
  border: 1px solid var(--app-border-strong, #4a4a4a);
  border-radius: 12px;
  background: var(--surface, #292929);
  box-shadow: 0 14px 34px rgb(0 0 0 / 36%);
}

.codex-quick-menu button {
  display: grid;
  grid-template-columns: 20px minmax(0, 1fr) auto;
  align-items: center;
  gap: 9px;
  min-height: 38px;
  padding: 0 10px;
  border: 0;
  border-radius: 8px;
  background: transparent;
  color: var(--text, #ddd);
  cursor: pointer;
  font-size: 13px;
  text-align: left;
}

.codex-quick-menu button:hover {
  background: var(--surface-hover, #3a3a3a);
  color: var(--text, #fff);
}

.codex-quick-menu kbd {
  color: var(--text-subtle, #949494);
  font-family: "JetBrains Mono", "Cascadia Code", Consolas, monospace;
  font-size: 10px;
}

.codex-send-label {
  color: var(--text-muted, #9d9d9d);
  font-size: 12px;
  white-space: nowrap;
}

.codex-send-button {
  display: grid;
  width: 35px;
  height: 35px;
  padding: 0;
  place-items: center;
  border: 0;
  border-radius: 50%;
  background: var(--brand, #446be4);
  color: #fff;
  cursor: pointer;
  transition:
    background-color 140ms ease,
    opacity 140ms ease,
    transform 100ms ease;
}

.codex-send-button:hover:not(:disabled) {
  background: var(--brand-hover, #5b7ff0);
}

.codex-send-button:active:not(:disabled) {
  transform: scale(0.95);
}

.codex-send-button:disabled {
  cursor: not-allowed;
  opacity: 0.36;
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
    bottom: 18px;
    padding: 0 14px;
  }

  .codex-context-tray {
    width: calc(100% - 20px);
    padding-right: 12px;
    padding-left: 12px;
  }

  .codex-welcome {
    padding: 0 18px 230px;
  }

  .codex-event-stream {
    padding-right: 18px;
    padding-left: 18px;
  }

  .codex-send-label {
    display: none;
  }
}

@media (max-height: 720px) {
  .codex-halftone {
    top: 22px;
    width: min(760px, 64vw);
  }

  .codex-welcome {
    padding-bottom: 224px;
  }

  .codex-welcome h1 {
    font-size: 30px;
  }

  .codex-composer-dock {
    bottom: 24px;
  }
}

@media (prefers-reduced-motion: reduce) {
  .codex-halftone,
  .codex-send-button {
    transition-duration: 0.01ms;
  }

  .spin {
    animation-duration: 0.01ms !important;
  }
}
</style>
