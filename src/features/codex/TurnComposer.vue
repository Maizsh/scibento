<script setup lang="ts">
import { ref, watch, onMounted, nextTick } from "vue";
import {
  Plus,
  Folder,
  ShieldCheck,
  ArrowUp,
  Square,
  LoaderCircle,
} from "lucide-vue-next";
import { activeProjects, type Asset } from "@/composables/useResearch";
import type { ApprovalMode } from "./permissions";
const props = defineProps<{
  paper?: string;
  scope: string;
  running: boolean;
  stopping?: boolean;
  references: Asset[];
  home?: boolean;
  session: string;
  locked?: boolean;
  directory?: string;
}>();
const prompt = defineModel<string>("prompt", { required: true });
const approval = defineModel<ApprovalMode>("approval", { required: true });
const emit = defineEmits<{
  submit: [];
  stop: [];
  mention: [offset: number];
  scope: [id: string];
  remove: [id: string];
  preview: [asset: Asset];
}>();
const input = ref<HTMLElement>();
let cursor: number | undefined;
let composing = false;
function beginComposition() {
  composing = true;
}
function focus() {
  const el = input.value;
  if (!el || props.running) return;
  el.focus();
  const selection = window.getSelection();
  if (!selection) return;
  const range = document.createRange();
  range.selectNodeContents(el);
  range.collapse(false);
  if (cursor != null) {
    let left = cursor;
    for (const child of el.childNodes) {
      const len = child.textContent?.length || 0;
      if (left <= len) {
        if (child.nodeType === 3) range.setStart(child, left);
        else if (left === 0) range.setStartBefore(child);
        else range.setStartAfter(child);
        range.collapse(true);
        break;
      }
      left -= len;
    }
  }
  selection.removeAllRanges();
  selection.addRange(range);
  cursor = undefined;
}
defineExpose({ focus });
function draw() {
  const el = input.value;
  if (!el || composing) return;
  const text = prompt.value;
  const refs = [...props.references].sort(
    (a, b) => b.name.length - a.name.length,
  );
  if (
    el.textContent === text &&
    el.querySelectorAll("[data-asset]").length === refs.length &&
    refs.every((a) =>
      Array.from(el.children).some(
        (x) => x.getAttribute("data-asset") === a.id,
      ),
    )
  )
    return;
  const focused = document.activeElement === el;
  el.replaceChildren();
  let pos = 0;
  for (let i = 0; i < text.length; i++) {
    if (text[i] !== "@") continue;
    const index = refs.findIndex((a) => text.startsWith("@" + a.name, i));
    if (index < 0) continue;
    const [a] = refs.splice(index, 1);
    el.append(text.slice(pos, i));
    const token = document.createElement("span");
    token.dataset.asset = a.id;
    token.title = a.path;
    token.textContent = "@" + a.name;
    token.contentEditable = "false";
    token.onclick = () => emit("preview", a);
    el.append(token);
    i += a.name.length;
    pos = i + 1;
  }
  if (pos < text.length) el.append(text.slice(pos));
  if (focused) focus();
}
function offset() {
  const el = input.value,
    sel = window.getSelection();
  if (!el || !sel?.rangeCount || !el.contains(sel.focusNode))
    return prompt.value.length;
  const r = document.createRange();
  r.selectNodeContents(el);
  r.setEnd(sel.focusNode!, sel.focusOffset);
  return r.toString().length;
}
function sync() {
  if (composing || !input.value) return;
  const el = input.value;
  for (const a of props.references)
    if (
      !Array.from(el.children).some(
        (x) => x.getAttribute("data-asset") === a.id,
      )
    )
      emit("remove", a.id);
  prompt.value = el.textContent || "";
  if (!prompt.value) el.replaceChildren();
}
function pick() {
  cursor = offset();
  emit("mention", cursor);
}
function type(e: KeyboardEvent) {
  if (props.running || composing || e.isComposing) return;
  if (e.key === "@") {
    e.preventDefault();
    pick();
  }
  if (e.key === "Enter") {
    e.preventDefault();
    if (e.shiftKey) insertText("\n");
    else if (prompt.value.trim() && !props.running) emit("submit");
  }
}
function insertText(text: string) {
  const el = input.value,
    selection = window.getSelection();
  if (!el || !selection?.rangeCount || !el.contains(selection.focusNode))
    return;
  const range = selection.getRangeAt(0);
  range.deleteContents();
  const node = document.createTextNode(text);
  range.insertNode(node);
  range.setStartAfter(node);
  range.collapse(true);
  selection.removeAllRanges();
  selection.addRange(range);
  sync();
}
function paste(e: ClipboardEvent) {
  if (!props.running) insertText(e.clipboardData?.getData("text/plain") || "");
}
watch(() => [prompt.value, props.references, props.session], draw, {
  flush: "post",
  deep: true,
});
watch(
  () => props.references.length,
  async (n, old) => {
    if (n > old && cursor != null) {
      cursor = undefined;
      await nextTick();
      focus();
    }
  },
);
onMounted(draw);
</script>
<template>
  <section class="composer" :class="{ home }">
    <slot />
    <div
      ref="input"
      role="textbox"
      aria-label="Agent 输入"
      aria-multiline="true"
      class="draft"
      :contenteditable="!running"
      @keydown="type"
      @input="sync"
      @compositionstart="beginComposition"
      @compositionend="
        composing = false;
        sync();
      "
      @paste.prevent="paste"
      @drop.prevent
    />
    <footer>
      <button
        aria-label="提及文件或成果"
        title="提及文件或成果"
        :disabled="running"
        @mousedown.prevent
        @click="pick"
      >
        <Plus :size="17" />
      </button>
      <span v-if="paper" class="paper-name" :title="paper">{{ paper }}</span
      ><label v-else :title="directory || '选择科研项目'"
        ><Folder :size="14" /><select
          aria-label="科研项目"
          :value="scope"
          :disabled="running || locked"
          @change="emit('scope', ($event.target as HTMLSelectElement).value)"
        >
          <option value="">未关联项目</option>
          <option v-for="p in activeProjects" :key="p.id" :value="p.id">
            {{ p.name }}
          </option>
        </select></label
      >
      <label :class="{ danger: approval === 'never' }"
        ><ShieldCheck :size="14" /><select
          aria-label="审批模式"
          :disabled="running"
          v-model="approval"
        >
          <option value="manual" title="编辑和联网前请求授权">请求批准</option>
          <option value="auto-review" title="由 Codex 审核额外权限请求">
            帮我批准
          </option>
          <option value="never" title="解除沙箱限制，可读写工作区外文件并联网">
            完全访问
          </option>
        </select></label
      >
      <button
        class="send"
        :disabled="running ? stopping : !prompt.trim()"
        :aria-label="running ? '停止任务' : '发送给 Agent'"
        @click="running ? emit('stop') : emit('submit')"
      >
        <LoaderCircle v-if="stopping" :size="16" /><Square
          v-else-if="running"
          :size="13"
          fill="currentColor"
        /><ArrowUp v-else :size="17" />
      </button>
    </footer>
  </section>
</template>
<style scoped>
.paper-name {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-size: 12px;
  color: var(--text-muted);
}
.composer {
  padding: 10px;
  border-radius: 15px;
  border: 1px solid var(--app-border-strong);
  background: var(--surface);
  color: var(--text);
  font-size: 14px;
  container-type: inline-size;
}
.composer:focus-within {
  border-color: var(--focus);
  box-shadow: 0 0 0 2px var(--tint);
}
.home {
  background: var(--bg);
  padding: 14px;
}
.home .draft {
  min-height: 76px;
  font-size: 15px;
}
.draft {
  min-height: 52px;
  max-height: 170px;
  overflow: auto;
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  user-select: text;
  outline: 0;
  padding: 4px 5px;
  line-height: 1.75;
}
.draft:empty:before {
  content: "输入任务…";
  color: var(--text-subtle);
  pointer-events: none;
}
.draft :deep([data-asset]) {
  color: var(--focus);
  background: var(--tint);
  border-radius: 5px;
  padding: 2px 4px;
  cursor: pointer;
}
footer,
button,
label {
  display: flex;
  align-items: center;
  gap: 5px;
}
footer {
  flex-wrap: wrap;
  color: var(--text-muted);
  font-size: 12px;
}
label,
button {
  border: 0;
  padding: 6px;
  min-width: 0;
  cursor: pointer;
  color: inherit;
  border-radius: 8px;
  background: transparent;
}
label:first-of-type {
  max-width: 44%;
  flex: 0 1 auto;
}
label:hover,
button:hover {
  background: var(--surface-hover);
}
select {
  font: inherit;
  color: inherit;
  outline-offset: 2px;
  min-width: 0;
  max-width: 100%;
  text-overflow: ellipsis;
  border: none;
  background: transparent;
  cursor: pointer;
}
svg {
  flex: none;
}
.danger {
  color: var(--danger, #ec8246);
}
.send {
  background: var(--brand);
  color: white;
  margin-left: auto;
  padding: 8px;
}
.send:hover {
  background: var(--focus);
}
@container (max-width:340px) {
  label svg {
    display: none;
  }
  label {
    padding-inline: 1px;
  }
  label:first-of-type {
    max-width: 32%;
  }
  footer {
    gap: 3px;
  }
}
</style>
