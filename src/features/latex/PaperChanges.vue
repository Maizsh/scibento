<script setup lang="ts">
import { ref, computed, onMounted } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { changeSpan } from "./outline";
import { vModal } from "@/composables/modal";
import { X } from "lucide-vue-next";
type Review = {
  id: string;
  time: number;
  state: string;
  files: { path: string; before: string | null; after: string | null }[];
};
const props = defineProps<{
  projectId: string;
  save: () => Promise<boolean>;
}>();
const emit = defineEmits<{ close: []; updated: [refresh: boolean] }>();
const list = ref<Review[]>([]),
  selected = ref<Review>(),
  file = ref(""),
  values = ref<string[]>(),
  error = ref(""),
  busy = ref(false);
const diff = computed(() =>
  values.value ? changeSpan(values.value[0]!, values.value[1]!) : null,
);
const labels: Record<string, string> = {
  pending: "待审阅",
  applied: "已应用",
  undone: "已撤销",
  applying: "应用中断",
  undoing: "撤销中断",
};
let token = 0;
function message(e: unknown) {
  return String((e as { message?: string })?.message || e);
}
async function select(r: Review, path = r.files[0]!.path) {
  const ticket = ++token;
  selected.value = r;
  file.value = path;
  values.value = undefined;
  error.value = "";
  try {
    const res = await invoke<string[]>("paper_diff", {
      projectId: props.projectId,
      id: r.id,
      path,
    });
    if (ticket === token) values.value = res;
  } catch (e) {
    error.value = message(e);
  }
}
onMounted(async () => {
  try {
    list.value = await invoke<Review[]>("paper_reviews", {
      projectId: props.projectId,
    });
    const first =
      list.value.find((r) => ["applying", "undoing"].includes(r.state)) ||
      list.value.find((r) => r.state === "pending") ||
      list.value[0];
    if (first) await select(first);
  } catch (e) {
    error.value = message(e);
  }
});
async function change(action: string) {
  if (!selected.value || busy.value) return;
  busy.value = true;
  try {
    if (action !== "discard" && !(await props.save()))
      throw Error("请先解决未保存的修改");
    await invoke("change_paper_review", {
      projectId: props.projectId,
      id: selected.value.id,
      action,
    });
    emit("updated", action !== "discard");
  } catch (e) {
    error.value = message(e);
  } finally {
    busy.value = false;
  }
}
</script>
<template>
  <dialog class="paper-review" v-modal @cancel.prevent="!busy && emit('close')">
    <header>
      <h2>Agent 修改记录</h2>
      <button title="关闭" :disabled="busy" @click="emit('close')">
        <X :size="16" />
      </button>
    </header>
    <main>
      <nav>
        <button
          v-for="r in list"
          :key="r.id"
          :class="{ on: selected?.id === r.id }"
          :disabled="busy"
          @click="select(r)"
        >
          {{ labels[r.state] }} · {{ r.files.length }} 个文件<small>{{
            new Date(r.time).toLocaleString()
          }}</small>
        </button>
      </nav>
      <section v-if="selected">
        <select
          v-model="file"
          aria-label="修改文件"
          @change="select(selected, file)"
        >
          <option v-for="f in selected.files" :key="f.path" :value="f.path">
            {{ f.before ? (f.after ? "修改" : "删除") : "新增" }} · {{ f.path }}
          </option>
        </select>
        <template v-if="diff">
          <p>原稿 · 第 {{ diff.line }} 行起</p>
          <pre>{{ diff.old || "（空）" }}</pre>
          <p>Agent 修改后</p>
          <pre class="next">{{ diff.next || "（空）" }}</pre>
        </template>
      </section>
      <p v-else>暂无修改记录</p>
    </main>
    <p v-if="error" role="alert">{{ error }}</p>
    <footer v-if="selected">
      <button
        v-if="selected.state === 'pending'"
        :disabled="busy"
        @click="change('discard')"
      >
        放弃这组修改
      </button>
      <button
        class="on"
        :disabled="busy || !values"
        @click="
          change(
            selected.state === 'applied'
              ? 'undo'
              : ['pending', 'undone'].includes(selected.state)
                ? 'apply'
                : 'recover',
          )
        "
      >
        {{
          selected.state === "applied"
            ? "撤销修改"
            : selected.state === "undone"
              ? "重新应用"
              : selected.state === "pending"
                ? "应用修改"
                : "恢复中断前状态"
        }}
        · {{ selected.files.length }} 个文件
      </button>
    </footer>
  </dialog>
</template>
<style scoped>
dialog {
  margin: auto;
  width: min(880px, 94vw);
  padding: 20px;
  background: var(--bg);
  color: var(--text);
  border: 1px solid var(--app-border);
  border-radius: 14px;
}
dialog::backdrop {
  background: #12191655;
}
header,
main,
footer {
  display: flex;
  justify-content: space-between;
  align-items: center;
  gap: 12px;
}
h2 {
  font-size: 17px;
  font-weight: 600;
}
main {
  height: 55vh;
  margin: 18px 0;
  align-items: stretch;
}
nav,
section {
  overflow: auto;
}
nav {
  width: 195px;
}
section {
  flex: 1;
  min-width: 0;
}
button,
select {
  background: var(--surface);
  color: inherit;
  border: 1px solid var(--app-border);
  padding: 8px;
  border-radius: 8px;
  cursor: pointer;
}
button:hover,
.on,
.next {
  background: var(--tint);
  color: var(--focus);
}
nav button,
select {
  width: 100%;
  margin-bottom: 6px;
  text-align: left;
}
small {
  display: block;
  color: var(--text-muted);
}
p {
  margin: 10px 0;
}
pre {
  background: var(--latex-error-bg);
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  padding: 12px;
  font: 13px/1.65 monospace;
}
[role="alert"],
pre:not(.next) {
  color: var(--latex-error);
}
footer {
  justify-content: flex-end;
}
</style>
