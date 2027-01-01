<script setup lang="ts">
import {
  computed,
  nextTick,
  onBeforeUnmount,
  onMounted,
  ref,
  watch,
} from "vue";
import { useAppearance } from "@/composables/useAppearance";
import { observePalette, terminalTheme } from "./terminalTheme";
import { Channel, invoke } from "@tauri-apps/api/core";
import { open, confirm } from "@tauri-apps/plugin-dialog";
import { Terminal } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import "@xterm/xterm/css/xterm.css";
import { FolderOpen, Square, TerminalSquare, RefreshCw } from "lucide-vue-next";

import { tools, type CliProvider } from "@/composables/agentTools";

const emit = defineEmits<{ running: [value: boolean] }>();
const props = defineProps<{
  provider: CliProvider;
  visible: boolean;
  root?: string;
  blocked: boolean;
}>();
const { resolvedTheme } = useAppearance();
const host = ref<HTMLDivElement>();
const label = computed(() => tools[props.provider]);
const chosen = ref("");
const directory = computed(() => chosen.value || props.root || "");
const liveRoot = ref("");
const folderName = computed(
  () => liveRoot.value.split(/[\\/]/).filter(Boolean).pop() || liveRoot.value,
);
const message = ref("");
const id = ref("");
const busy = ref(false);
watch(() => !!id.value, (value) => emit("running", value));
let term: Terminal | undefined;
let observer: ResizeObserver | undefined;
let disposed = false;
let frame = 0;

async function browse() {
  const path = await open({
    directory: true,
    defaultPath: directory.value || undefined,
  });
  if (path) chosen.value = path;
}
function fit() {
  cancelAnimationFrame(frame);
  frame = requestAnimationFrame(() => {
    if (props.visible && host.value?.clientWidth && host.value.clientHeight)
      addon?.fit();
  });
}
let addon: FitAddon | undefined;
function focus() {
  if (!props.visible) return;
  fit();
  requestAnimationFrame(() => {
    if (props.visible) term?.focus();
  });
}
let notifyPalette: (() => void) | undefined;
watch(
  resolvedTheme,
  (mode) => {
    if (!term) return;
    term.options.theme = terminalTheme(mode);
    notifyPalette?.();
  },
  { flush: "post" },
);
watch(() => props.visible, focus, { flush: "post" });
onMounted(() => {
  observer = new ResizeObserver(fit);
  observer.observe(host.value!);
});
function cleanup() {
  const old = id.value;
  id.value = "";
  busy.value = false;
  if (old) void invoke("cli_stop", { id: old });
  notifyPalette = undefined;
  term?.dispose();
  term = undefined;
  addon = undefined;
}
onBeforeUnmount(() => {
  disposed = true;
  observer?.disconnect();
  cancelAnimationFrame(frame);
  cleanup();
});

async function start() {
  if (busy.value || id.value || props.blocked || !directory.value) return;
  message.value = "";
  liveRoot.value = directory.value;
  busy.value = true;
  await nextTick();
  if (disposed) return;
  try {
    const terminal = new Terminal({
      fontFamily:
        '"SF Mono", Menlo, Consolas, "Liberation Mono", "HarmonyOS Sans SC", monospace',
      fontSize: 13,
      lineHeight: 1.35,
      minimumContrastRatio: 4.5,
      cursorBlink: true,
      scrollback: 4000,
      theme: terminalTheme(resolvedTheme.value),
    });
    term = terminal;
    notifyPalette = observePalette(terminal, () => resolvedTheme.value);
    addon = new FitAddon();
    terminal.loadAddon(addon);
    terminal.open(host.value!);
    addon.fit();
    const output = new Channel<number[]>();
    const report = (e: unknown) => {
      if (term === terminal) message.value = String(e);
    };
    // A terminal may answer device queries before the start command resolves.
    let queued = "";
    terminal.onData((data) => {
      if (!id.value) queued += data;
      else void invoke("cli_write", { id: id.value, data }).catch(report);
    });
    terminal.onResize(({ cols, rows }) => {
      if (id.value)
        void invoke("cli_resize", { id: id.value, cols, rows }).catch(report);
    });
    output.onmessage = (bytes) => {
      if (term !== terminal) return;
      if (bytes.length) terminal.write(new Uint8Array(bytes));
      else {
        const buffer = terminal.buffer.active;
        const tail = Array.from(
          { length: Math.min(buffer.length, 8) },
          (_, i) =>
            buffer.getLine(buffer.length - 1 - i)?.translateToString(true),
        )
          .reverse()
          .join("\n")
          .trim();
        cleanup();
        message.value = tail || `${label.value} 已退出`;
      }
    };
    const session = await invoke<string>("cli_start", {
      provider: props.provider,
      root: liveRoot.value,
      cols: terminal.cols,
      rows: terminal.rows,
      output,
    });
    if (term !== terminal) return void invoke("cli_stop", { id: session });
    id.value = session;
    busy.value = false;
    if (queued) await invoke("cli_write", { id: session, data: queued });
    focus();
  } catch (error) {
    if (disposed) return;
    cleanup();
    message.value = String(error);
  }
}
async function stop() {
  const session = id.value;
  if (
    (await confirm(`结束当前 ${label.value} 进程？运行中的任务将中断。`, {
      title: "原生 CLI",
    })) &&
    session === id.value
  )
    cleanup();
}
function refresh() {
  window.dispatchEvent(
    new CustomEvent("paper:changed", { detail: liveRoot.value }),
  );
}
</script>

<template>
  <div class="native-cli" @keydown.stop @drop.stop.prevent>
    <div v-if="!id && !busy" class="launch">
      <TerminalSquare :size="26" />
      <strong>{{ label }} CLI</strong>
      <button class="directory" @click="browse" :title="directory">
        <FolderOpen :size="16" />{{ directory || "选择工作目录" }}
      </button>
      <p>使用本机 {{ label }} 配置，直接修改文件，不经过 SciBento 改稿审阅。并行运行时请避免同时编辑同一文件。</p>
      <button class="start" :disabled="!directory || blocked" @click="start">
        {{ blocked ? "请先保存论文" : `启动 ${label}` }}
      </button>
    </div>
    <Teleport v-if="visible" to="#native-cli-toolbar">
      <div class="toolbar">
        <span>{{ label }} CLI</span>
        <template v-if="id || busy">
          <span :title="liveRoot">{{ folderName }}</span>
          <button
            v-if="liveRoot === root"
            title="重新载入论文"
            aria-label="重新载入论文"
            @click="refresh"
          >
            <RefreshCw />
          </button>
          <button
            class="stop"
            :title="`结束 ${label} 进程`"
            :aria-label="`结束 ${label} 进程`"
            :disabled="busy"
            @click="stop"
          >
            <Square />
          </button>
        </template>
      </div>
    </Teleport>
    <div v-show="id || busy" ref="host" class="terminal-host" />
    <p v-if="message" role="status">{{ message }}</p>
  </div>
</template>

<style scoped>
.native-cli {
  min-width: 0;
  min-height: 0;
  display: flex;
  flex-direction: column;
  overflow: auto;
}
.launch {
  margin: auto;
  width: min(88%, 330px);
  display: grid;
  gap: 14px;
  justify-items: start;
  padding: 24px 0;
}
.launch strong {
  font-size: 19px;
}
.toolbar span {
  overflow: hidden;
  white-space: nowrap;
  text-overflow: ellipsis;
}
.native-cli button {
  display: flex;
  align-items: center;
  gap: 8px;
  border-radius: 6px;
  padding: 7px;
  color: inherit;
  cursor: pointer;
  font-size: 13px;
}
.native-cli button:hover {
  background: #8882;
}
.launch .directory {
  width: 100%;
  text-align: left;
  overflow-wrap: anywhere;
  border: 1px solid var(--app-border);
}
.directory svg {
  flex: none;
}
.launch .start {
  background: var(--text);
  color: var(--bg);
  justify-content: center;
  width: 100%;
  padding: 10px;
}
.launch .start:hover {
  opacity: 0.88;
}
.native-cli p,
.toolbar {
  color: var(--text-muted);
  font-size: 12px;
  line-height: 1.6;
  overflow-wrap: anywhere;
  margin: 0;
}
.native-cli > p {
  padding: 12px;
  white-space: pre-wrap;
}
:global(#native-cli-toolbar) {
  min-width: 0;
  flex: 1;
}
.toolbar {
  display: flex;
  align-items: center;
  gap: 2px;
}
.toolbar span {
  border-left: 1px solid var(--app-border-strong);
  margin-left: 4px;
  padding-inline: 10px 4px;
}
.toolbar .stop:hover {
  color: var(--danger, #d65f63);
}
.terminal-host {
  min-height: 0;
  flex: 1;
  padding: 12px 8px 10px 14px;
  background: var(--bg);
  overflow: hidden;
  user-select: text;
}
/* Some Codex builds cache the initial OSC 11 background for the composer
   even when they don't subscribe to palette reports. Only recolor those
   stale surfaces. Leave PTY bytes, ANSI highlighting and selection intact. */
:root[data-theme="light"] .terminal-host :deep(.xterm-rows span:is(
  [style*="background-color:#343538"],
  [style*="background-color: rgb(52, 53, 56)"]
):not(.xterm-cursor)),
:root[data-theme="dark"] .terminal-host :deep(.xterm-rows span:is(
  [style*="background-color:#f4f4f4"],
  [style*="background-color: rgb(244, 244, 244)"]
):not(.xterm-cursor)) {
  background-color: var(--surface-strong) !important;
  color: var(--text) !important;
}
.terminal-host :deep(.xterm-rows .xterm-dim:not([style*="background-color"])) {
  color: var(--text-muted);
}
</style>
