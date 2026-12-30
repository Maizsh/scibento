<script setup lang="ts">
import { ref, watch, computed } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { Folder, File, ArrowLeft } from "lucide-vue-next";
import {
  assets,
  projects,
  report,
  sizeLabel,
  loadCatalog,
  type Asset,
} from "@/composables/useResearch";
const props = defineProps<{ scope: string; start?: string }>();
const emit = defineEmits<{
  select: [asset: Asset];
  open: [asset: Asset];
  clear: [];
}>();
type Entry = {
  rel: string;
  dir: boolean;
  kind: string;
  id: string;
  size: number;
  visible: boolean;
};
const dir = ref(props.start || ""),
  query = ref(""),
  offset = ref(0),
  total = ref(0),
  rows = ref<Entry[]>([]),
  menu = ref(""),
  busy = ref(false);
const project = computed(() =>
  projects.value.find((p) => p.id === props.scope),
);
const cmd = <T,>(action: string, payload: object) =>
  invoke<T>("organize_project", { project: props.scope, action, payload });
let seq = 0;
function go(path: string) {
  emit("clear");
  dir.value = path;
  query.value = "";
  offset.value = 0;
  menu.value = "";
}
watch(query, () => (offset.value = 0));
watch(
  [assets, dir, query, offset, () => props.scope],
  (_, __, cleanup) => {
    const n = ++seq;
    const timer = setTimeout(
      async () => {
        try {
          const result = await cmd<{ list: Entry[]; total: number }>("browse", {
            dir: dir.value,
            query: query.value,
            offset: offset.value,
          });
          if (n !== seq) return;
          rows.value = result.list;
          total.value = result.total;
          if (!rows.value.length && offset.value) offset.value = 0;
        } catch (e) {
          report(e);
        }
      },
      query.value ? 180 : 0,
    );
    cleanup(() => clearTimeout(timer));
  },
  { immediate: true },
);
async function act(action: string, rel: string) {
  busy.value = true;
  menu.value = "";
  try {
    await cmd(action, { rel });
    await loadCatalog();
    report("已更新，可在「资源 → 整理 → 历史」撤销");
  } catch (e) {
    report(e);
  } finally {
    busy.value = false;
  }
}
function asset(f: Entry): Asset {
  const root = project.value?.root || "";
  const path =
    root +
    (root.includes("\\") ? "\\" : "/") +
    f.rel.split("/").join(root.includes("\\") ? "\\" : "/");
  return (
    assets.value.find((a) => a.path === path) ?? {
      id: f.id,
      path,
      name: f.rel.split("/").pop()!,
      kind: f.kind,
      size: f.size,
      modified: 0,
      projects: [props.scope],
      tags: "",
      origin: "folder",
      external: "",
      favorite: false,
      indexed: false,
    }
  );
}
</script>
<template>
  <section class="files" @click="menu = ''">
    <div class="bar">
      <button :disabled="!dir" @click="go(dir.replace(/[^/]+\/$/, ''))">
        <ArrowLeft :size="15" />上级</button
      ><b>{{ dir || "项目根目录" }}</b>
      <input type="search" v-model="query" placeholder="搜索此目录及子目录" />
      <button @click="act('group', dir.slice(0, -1) || '.')" :disabled="busy">
        将此目录收为程序
      </button>
    </div>
    <p>{{ total }} 项 · 已过滤依赖、隐藏文件和忽略项。收录与移出均保留原件。</p>
    <div
      v-for="f in rows"
      :key="f.rel"
      class="row"
      @contextmenu.stop.prevent="menu = f.rel"
    >
      <button
        class="name"
        :title="f.rel"
        @click="f.dir ? go(f.rel + '/') : emit('select', asset(f))"
        @dblclick="!f.dir && emit('open', asset(f))"
      >
        <component :is="f.dir ? Folder : File" :size="16" /><span>{{
          f.rel.slice(dir.length)
        }}</span>
      </button>
      <small>{{
        f.visible ? "已收录" : f.dir ? "目录" : sizeLabel(f.size)
      }}</small>
      <button
        :disabled="busy"
        @click="act(f.visible ? 'exclude' : f.dir ? 'group' : 'include', f.rel)"
      >
        {{ f.visible ? "移出资源库" : f.dir ? "收为程序" : "收录" }}
      </button>
      <button
        :aria-label="'更多操作 ' + f.rel"
        :aria-expanded="menu === f.rel"
        @click.stop="menu = menu === f.rel ? '' : f.rel"
      >
        •••
      </button>
      <div v-if="menu === f.rel" class="extra">
        <button @click="act('restore', f.rel)">恢复默认</button>
        <button @click="act('ignore', f.rel)">
          忽略{{ f.dir ? "目录" : "文件" }}
        </button>
      </div>
    </div>
    <div class="bar" v-if="total > 50">
      <button :disabled="offset === 0" @click="offset -= 50">上一页</button
      >{{ offset + 1 }} – {{ Math.min(offset + 50, total) }} / {{ total
      }}<button :disabled="offset + 50 >= total" @click="offset += 50">
        下一页
      </button>
    </div>
  </section>
</template>
<style scoped>
.bar,
.row,
button,
.extra {
  display: flex;
  align-items: center;
  gap: 8px;
}
.bar,
.row {
  flex-wrap: wrap;
  padding: 6px 0;
}
.row {
  border-bottom: 1px solid var(--app-border);
}
p,
small {
  color: var(--text-subtle);
  font-size: 12px;
}
button,
input {
  font: inherit;
  background: var(--surface);
  color: inherit;
  border: 0;
  padding: 7px 10px;
  border-radius: 7px;
  min-width: 0;
}
button {
  cursor: pointer;
}
button:hover {
  background: var(--surface-hover);
  color: var(--focus);
}
.name,
b {
  flex: 1;
  min-width: 100px;
  overflow-wrap: anywhere;
  text-align: left;
}
.name {
  background: none;
}
.name svg {
  flex-shrink: 0;
  color: var(--focus);
}
.extra {
  width: 100%;
  flex-wrap: wrap;
  justify-content: flex-end;
}
</style>
