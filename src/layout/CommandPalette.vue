<script setup lang="ts">
import { shortcutModifier } from "@/lib/platform";
import { ref, computed, watch, nextTick, onMounted } from "vue";
import {
  activeProjects,
  useSearch,
  type Asset,
} from "@/composables/useResearch";
import {
  actions,
  globalViews,
  library,
  type Tab,
} from "@/composables/useWorkspaceTabs";
import { papers, type Paper } from "@/composables/useWriting";
import { history, detail } from "@/features/artifacts/history";
import { Search } from "lucide-vue-next";
const props = defineProps<{
  sessions: { id: string; title: string }[];
  recent: Tab[];
}>();
import { type WorkItem } from "@/composables/useProjectWork";
const emit = defineEmits<{
  work: [w: WorkItem];
  paper: [p: Paper];
  close: [];
  go: [t: Tab];
  action: [a: string];
  open: [a: Asset];
  attach: [a: Asset];
  chat: [id: string];
  use: [id: string];
}>();
const { query, results } = useSearch(),
  input = ref<HTMLInputElement>(),
  list = ref<HTMLElement>(),
  index = ref(0);
onMounted(() => input.value?.focus());
const items = computed(() => {
  const q = query.value.trim().toLowerCase();
  const rows: {
    group: string;
    name: string;
    run: (attach: boolean) => void;
    refable: boolean;
  }[] = [];
  function add(
    group: string,
    name: string,
    run: (a: boolean) => void,
    refable = false,
  ) {
    if (group === "资源" || name.toLowerCase().includes(q))
      rows.push({ group, name, run, refable });
  }
  papers.value.forEach((p) => add("论文", p.title, () => emit("paper", p)));
  if (!q)
    props.recent
      .filter((t) => t.kind === "paper")
      .slice(0, 5)
      .forEach((t) => add("最近", t.title, () => emit("go", t)));
  if (!q) {
    for (const a of [actions[4], actions[5], actions[2], actions[3]]) {
      add("操作", a, () => emit("action", a));
    }
    return rows;
  }
  globalViews.forEach((t) => add("前往", t.title, () => emit("go", t)));
  [actions[4], actions[5], actions[2], actions[3], "设置"].forEach((a) =>
    add("操作", a, () => emit("action", a)),
  );
  activeProjects.value.forEach((p) =>
    add("项目", p.name, () => emit("go", library("概览", p.id, p.name))),
  );
  results.value
    .filter((a) => a.origin !== "slides" && !/\.pptx?$/i.test(a.path))
    .forEach((a) =>
      add(
        "资源",
        a.name + " · " + a.kind,
        (b) => (b ? emit("attach", a) : emit("open", a)),
        true,
      ),
    );
  history.value.versions.forEach((v) =>
    add(
      "成果",
      v.title + " v" + v.version,
      (b) => (b ? emit("use", v.id) : (detail.value = v.id)),
      true,
    ),
  );
  props.sessions
    .filter((s) => s.title !== "新会话")
    .forEach((s) => add("会话", s.title, () => emit("chat", s.id)));
  history.value.runs.forEach((r) =>
    add("任务", r.prompt, () => emit("chat", r.workspace)),
  );
  return rows;
});
watch(items, () => {
  index.value = 0;
  if (list.value) list.value.scrollTop = 0;
});
function move(d: number) {
  index.value = Math.max(0, Math.min(items.value.length - 1, index.value + d));
  nextTick(() =>
    list.value?.children[index.value]?.scrollIntoView({ block: "nearest" }),
  );
}
function choose(i: number, attach = false) {
  const row = items.value[i];
  if (row) {
    emit("close");
    row.run(attach);
  }
}
</script>
<template>
  <div class="pop-shade palette" @mousedown.self="emit('close')">
    <section role="dialog" aria-label="全局搜索">
      <label
        ><Search /><input
          v-model="query"
          ref="input"
          placeholder="搜索论文、文献、素材或会话"
          @keydown.down.prevent="move(1)"
          @keydown.up.prevent="move(-1)"
          @keydown.enter.prevent="
            !$event.isComposing &&
            choose(index, $event.metaKey || $event.ctrlKey)
          "
      /></label>
      <div ref="list">
        <button
          v-for="(r, i) in items"
          :key="i"
          :class="{ chosen: i === index }"
          @click="choose(i, $event.metaKey || $event.ctrlKey)"
          @mousemove="index = i"
        >
          <small>{{ r.group }}</small
          ><span>{{ r.name }}</span
          ><kbd v-if="i === index && r.refable"
            >{{ shortcutModifier }} ↵ 引用</kbd
          >
        </button>
        <p v-if="!items.length">没有匹配结果</p>
      </div>
      <footer>↑ ↓ 选择　 ↵ 打开　 Esc 关闭</footer>
    </section>
  </div>
</template>
