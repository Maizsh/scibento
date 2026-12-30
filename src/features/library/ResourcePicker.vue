<script setup lang="ts">
import { ref, computed, onMounted } from "vue";
import { Search, X, Check } from "lucide-vue-next";
import {
  useSearch,
  activeProjects,
  icons,
  type Asset,
} from "@/composables/useResearch";
import { history, latest, type Version } from "../artifacts/history";
const showResults = ref(false);
const props = defineProps<{
  current?: Asset | null;
  project: string;
  selected: Asset[];
}>();
const emit = defineEmits<{
  use: [v: Version];
  close: [];
  current: [];
  add: [items: Asset[]];
}>();
const { query, results } = useSearch();
const scope = ref(props.project);
const input = ref<HTMLInputElement>();
const picks = ref<Asset[]>([...props.selected]);
const items = computed(() =>
  results.value
    .filter((a) => !scope.value || a.projects.includes(scope.value))
    .slice(0, 60),
);
const versions = computed(() =>
  latest(
    history.value.versions.filter(
      (v) =>
        !v.archived &&
        (!scope.value || v.project === scope.value) &&
        [v.title, ...v.files.map((f) => f.path)]
          .join(" ")
          .toLowerCase()
          .includes(query.value.trim().toLowerCase()),
    ),
  ),
);
function selectFirst(event: KeyboardEvent) {
  if (event.isComposing) return;
  if (showResults.value) {
    if (versions.value.length) emit("use", versions.value[0]);
  } else if (items.value.length) toggle(items.value[0]);
}
function toggle(a: Asset) {
  const i = picks.value.findIndex((p) => p.id === a.id);
  if (i >= 0) picks.value.splice(i, 1);
  else if (picks.value.length < 12) picks.value.push(a);
}
onMounted(() => input.value?.focus());
</script>
<template>
  <div
    class="veil"
    @click.self="emit('close')"
    @keydown.esc.stop="emit('close')"
  >
    <div
      class="picker"
      role="dialog"
      aria-modal="true"
      aria-label="引用科研资源"
    >
      <header>
        <Search :size="17" /><input
          ref="input"
          v-model="query"
          type="search"
          :placeholder="
            showResults ? '查找成果或关联文件…' : '查找文件、标签、正文…'
          "
          @keydown.enter.prevent="selectFirst"
        />
        <select v-model="scope" aria-label="项目范围">
          <option value="">全部资源</option>
          <option v-for="p in activeProjects" :key="p.id" :value="p.id">
            {{ p.name }}
          </option>
        </select>
        <button aria-label="关闭" @click="emit('close')">
          <X :size="16" />
        </button>
      </header>
      <nav aria-label="引用类型">
        <button :aria-pressed="!showResults" @click="showResults = false">
          资源
        </button>
        <button :aria-pressed="showResults" @click="showResults = true">
          科研成果
        </button>
      </nav>
      <div v-if="showResults" class="list">
        <p v-if="!versions.length">暂无匹配成果，请检查关键词或项目范围。</p>
        <button v-for="v in versions" :key="v.id" @click="emit('use', v)">
          {{ v.title }} · v{{ v.version }} · {{ v.files.length }} 个文件
        </button>
        <p v-if="versions.length">
          选择后会引用该版本的全部文件，并切换到成果所属项目。
        </p>
      </div>
      <div v-else class="list">
        <button v-if="current && !query" @click="emit('current')">
          当前文件 · {{ current.name }}
        </button>
        <button
          v-for="a in items"
          :key="a.id"
          :title="a.path"
          @click="toggle(a)"
        >
          <component :is="icons[a.kind]" :size="18" /><span
            >{{ a.name }}<small>{{ a.path }}</small></span
          ><Check v-if="picks.some((p) => p.id === a.id)" :size="17" />
        </button>
        <p v-if="!items.length">暂无匹配资源，请切换项目范围或先绑定文件夹。</p>
      </div>
      <footer v-if="!showResults">
        已选 {{ picks.length }} / 12<button
          :disabled="!picks.length && !selected.length"
          @click="emit('add', picks)"
        >
          {{ picks.length ? "引用资源" : "清空引用" }}
        </button>
      </footer>
    </div>
  </div>
</template>
<style scoped>
.veil {
  position: fixed;
  inset: 0;
  z-index: 190;
  background: #0006;
  display: grid;
  place-items: center;
  color: var(--text);
  font-size: 13px;
}
.picker {
  width: min(560px, 92vw);
  background: var(--bg);
  border: 1px solid var(--app-border-strong);
  box-shadow: 0 20px 65px #0004;
  border-radius: 15px;
  overflow: hidden;
}
nav {
  display: flex;
  padding: 6px 8px 0;
  gap: 6px;
}
nav button[aria-pressed="true"] {
  color: var(--focus);
  background: var(--tint);
}
header,
footer,
button {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 12px 15px;
}
header {
  border-bottom: 1px solid var(--app-border);
}
input,
select,
button {
  font: inherit;
  color: inherit;
  background: none;
  border: 0;
}
select {
  max-width: 140px;
  background: var(--surface);
  padding: 6px;
  border-radius: 6px;
}
input,
span {
  flex: 1;
  min-width: 0;
  outline: none;
}
button {
  cursor: pointer;
  padding: 8px;
  border-radius: 7px;
  text-align: left;
}
button:hover {
  background: var(--surface);
}
span,
small {
  display: block;
  overflow: hidden;
  white-space: nowrap;
  text-overflow: ellipsis;
}
small {
  color: var(--text-subtle);
  margin-top: 4px;
}
.list {
  height: min(42vh, 370px);
  overflow: auto;
  padding: 8px;
}
.list button {
  width: 100%;
}
.list svg {
  color: var(--focus);
}
footer {
  justify-content: space-between;
  border-top: 1px solid var(--app-border);
  color: var(--text-subtle);
}
footer button {
  background: var(--brand);
  color: white;
  padding: 7px 15px;
}
</style>
