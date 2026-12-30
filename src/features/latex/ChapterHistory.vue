<script setup lang="ts">
import { computed, ref, onMounted } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { vModal } from "@/composables/modal";
import { changeSpan } from "./outline";
import { X } from "lucide-vue-next";
interface Version {
  id: string;
  time: number;
  name: string;
}
const props = defineProps<{
  projectId: string;
  path: string;
  text: string;
  restore: (value: string) => Promise<boolean>;
}>();
const emit = defineEmits<{ close: []; reviews: [] }>();
const versions = ref<Version[]>([]),
  chosen = ref(""),
  source = ref<string>(),
  name = ref(""),
  error = ref(""),
  busy = ref(false);
const diff = computed(() => changeSpan(props.text, source.value ?? props.text));
async function select(id: string) {
  chosen.value = id;
  source.value = undefined;
  try {
    const text = await invoke<string>("read_chapter_version", {
      projectId: props.projectId,
      id,
    });
    if (chosen.value === id) source.value = text;
  } catch (e) {
    error.value = String(e);
  }
}
async function run(fn: () => Promise<void>) {
  if (busy.value) return;
  busy.value = true;
  error.value = "";
  try {
    await fn();
  } catch (e) {
    error.value = String(e);
  } finally {
    busy.value = false;
  }
}
const params = () => ({ projectId: props.projectId, path: props.path });
onMounted(() =>
  run(async () => {
    versions.value = await invoke<Version[]>("chapter_versions", params());
    if (versions.value.length) await select(versions.value[0].id);
  }),
);
async function save(label: string) {
  const v = await invoke<Version>("save_chapter_version", {
    ...params(),
    expected: props.text,
    name: label,
  });
  versions.value.unshift(v);
  return v;
}
function saveNamed() {
  if (name.value.trim())
    void run(async () => {
      const v = await save(name.value.trim());
      name.value = "";
      await select(v.id);
    });
}
function revert() {
  void run(async () => {
    const target = source.value;
    if (target === undefined || target === props.text) return;
    await save("恢复前自动保存");
    if (await props.restore(target)) emit("close");
    else error.value = "未能写入，原版本已保留。";
  });
}
</script>
<template>
  <dialog
    class="chapter-history"
    v-modal
    @cancel.prevent="!busy && emit('close')"
  >
    <header>
      <h2>章节版本</h2>
      <button :disabled="busy" @click="emit('reviews')">Agent 修改记录</button>
      <span>{{ path }}</span
      ><button title="关闭" :disabled="busy" @click="emit('close')">
        <X :size="17" />
      </button>
    </header>
    <main>
      <nav>
        <button
          v-for="v in versions"
          :key="v.id"
          :class="{ chosen: chosen === v.id }"
          @click="select(v.id)"
          :disabled="busy"
        >
          {{ v.name }}<small>{{ new Date(v.time).toLocaleString() }}</small>
        </button>
      </nav>
      <section>
        <p v-if="!versions.length">当前文件还没有保存版本。</p>
        <template v-else-if="source !== undefined">
          <p v-if="source === text">此版本与当前内容一致</p>
          <template v-else
            ><p>当前内容 · 第 {{ diff.line }} 行起</p>
            <pre>{{ diff.old || "（空）" }}</pre>
            <p>恢复后</p>
            <pre class="next">{{ diff.next || "（空）" }}</pre>
          </template></template
        >
      </section>
    </main>
    <p v-if="error" role="alert">{{ error }}</p>
    <form @submit.prevent="saveNamed">
      <input v-model="name" maxlength="100" placeholder="版本名称" /><button
        :disabled="busy || !name.trim()"
      >
        保存当前版本</button
      ><button
        type="button"
        :disabled="busy || source === undefined || source === text"
        @click="revert"
      >
        恢复此文件
      </button>
    </form>
  </dialog>
</template>
<style scoped>
dialog {
  margin: auto;
  border-radius: 15px;
  border: 1px solid var(--app-border);
  width: min(800px, 94vw);
  color: var(--text);
  background: var(--bg);
  padding: 22px;
}
dialog::backdrop {
  background: #10242144;
  backdrop-filter: blur(3px);
}
header,
form,
main {
  display: flex;
  gap: 10px;
  align-items: center;
}
h2 {
  font-size: 18px;
  font-weight: 600;
  flex: none;
}
header span {
  color: var(--text-muted);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
header button,
form button:last-child {
  margin-left: auto;
}
button,
input {
  padding: 8px 12px;
  border-radius: 8px;
  border: 1px solid var(--app-border);
  color: inherit;
  background: var(--surface);
  min-width: 0;
}
button:hover,
.chosen {
  background: var(--tint);
  color: var(--focus);
}
button:disabled {
  opacity: 0.45;
}
main {
  align-items: stretch;
  height: 46vh;
  margin: 18px 0;
}
nav {
  width: 195px;
  border-right: 1px solid var(--app-border);
  padding-right: 10px;
}
nav,
section {
  overflow: auto;
}
nav button {
  display: block;
  text-align: left;
  width: 100%;
  margin-bottom: 5px;
  overflow-wrap: anywhere;
}
small {
  display: block;
  color: var(--text-muted);
}
section {
  flex: 1;
  padding: 8px;
}
pre {
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  background: var(--latex-error-bg);
  color: var(--latex-error);
  padding: 10px;
  margin: 8px 0;
  font: 13px/1.7 monospace;
}
.next {
  background: var(--tint);
  color: var(--focus);
}
[role="alert"] {
  color: var(--latex-error);
}
form button:last-child {
  background: var(--brand);
  color: white;
}
</style>
