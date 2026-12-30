<script setup lang="ts">
import { computed, ref, watch } from "vue";
import { invoke } from "@tauri-apps/api/core";
import {
  ListTree,
  BookOpen,
  Shapes,
  FolderTree,
  Settings2,
  Plus,
  Paperclip,
  Search,
  ChevronLeft,
} from "lucide-vue-next";
import {
  assets,
  type Asset,
  report,
  loadCatalog,
} from "@/composables/useResearch";
import { open } from "@tauri-apps/plugin-dialog";
import ResourcePreview from "../library/ResourcePreview.vue";
import type { LatexProject, LatexCompletionContext } from "./types";
import { buildOutline, type Heading } from "./outline";
import { vModal } from "@/composables/modal";
import { isInsertableImagePath } from "./imageInsert";
const props = defineProps<{
  project: LatexProject;
  line: number;
  path: string;
  text: string;
  completion: LatexCompletionContext;
  compact: boolean;
  active: boolean;
}>();
const emit = defineEmits<{
  navigate: [row: Heading];
  settings: [];
  attach: [a: Asset];
  open: [a: Asset];
  insert: [a: Asset];
  cite: [key: string];
  image: [path: string];
  section: [name: string];
}>();
const sections = ["论文大纲", "文献", "素材", "工程文件"];
const view = ref(0),
  previous = ref(0),
  query = ref(""),
  adding = ref(false),
  heading = ref("");
watch(
  () => props.compact,
  (small) => {
    if (small) {
      previous.value = view.value;
      view.value = -1;
    } else view.value = previous.value;
  },
  { immediate: true },
);
watch(view, () => (query.value = ""));
const sources = ref(new Map<string, string>());
const outline = computed(() => {
  const copy = new Map(sources.value);
  if (props.path) copy.set(props.path, props.text);
  return buildOutline(props.project.mainFile, copy);
});
const highlighted = computed(() => {
  const list = outline.value.filter((h) => h.path === props.path);
  return [...list].reverse().find((h) => h.line <= props.line) || list[0];
});
watch(
  () => [props.project.id, props.project.files, props.project.mainFile],
  async (_, __, cleanup) => {
    let stopped = false;
    cleanup(() => (stopped = true));
    const id = props.project.id,
      queue = [props.project.mainFile],
      read = new Map<string, string>(),
      seen = new Set<string>();
    const files = new Set<string>();
    function walk(nodes: LatexProject["files"]) {
      for (const n of nodes)
        n.kind === "folder" ? walk(n.children) : files.add(n.path);
    }
    walk(props.project.files);
    let bytes = 0;
    while (queue.length && !stopped && seen.size < 300 && bytes < 8_000_000) {
      const path = queue.shift()!;
      if (seen.has(path) || !files.has(path)) continue;
      seen.add(path);
      try {
        const source = await invoke<string>("read_latex_file", {
          projectId: id,
          path,
        });
        if (stopped) return;
        bytes += source.length;
        read.set(path, source);
        for (const part of source.matchAll(
          /\\(?:input|include)\s*(?:\{([^}]+)\}|([^\s\\]+))/g,
        )) {
          const key = (part[1] || part[2])
            .trim()
            .replace(/^\.\//, "")
            .replace(/(?:\.tex)?$/i, ".tex");
          queue.push(
            files.has(key)
              ? key
              : path.slice(0, path.lastIndexOf("/") + 1) + key,
          );
        }
      } catch {
        /* Missing and dynamic imports remain accessible through the file tree. */
      }
    }
    if (!stopped) sources.value = read;
  },
  { immediate: true },
);
watch(
  () => [props.path, props.text],
  () => {
    if (props.path && props.active) sources.value.set(props.path, props.text);
  },
);
const items = computed(() =>
  assets.value
    .filter(
      (a) =>
        (view.value === 1
          ? a.kind === "文献"
          : !["文献", "文稿", "程序项目"].includes(a.kind) &&
            a.origin !== "slides" &&
            !/\.pptx?$/i.test(a.path)) && matches(a.name),
    )
    .sort((a, b) => Number(b.favorite) - Number(a.favorite)),
);
const matches = (name: string) =>
  name.toLowerCase().includes(query.value.trim().toLowerCase());
const count = ref(30);
watch(query, () => (count.value = 30));
async function add() {
  if (view.value === 0) {
    heading.value = "";
    adding.value = true;
    return;
  }
  try {
    const source = await open({
      multiple: false,
      filters:
        view.value === 1 ? [{ name: "PDF", extensions: ["pdf"] }] : undefined,
    });
    if (!source) return;
    await invoke("import_resource", { source, project: "" });
    await loadCatalog(true);
  } catch (e) {
    report(e);
  }
}
</script>
<template>
  <nav class="write-rail">
    <button
      v-for="(name, i) in sections"
      :key="name"
      :title="name"
      :aria-pressed="view === i"
      @click="view = view === i ? -1 : i"
    >
      <component :is="[ListTree, BookOpen, Shapes, FolderTree][i]" :size="19" />
    </button>
    <button title="设置" style="margin-top: auto" @click="emit('settings')">
      <Settings2 :size="18" />
    </button>
  </nav>
  <aside v-if="view >= 0" class="writing-side" :class="{ tree: view === 3 }">
    <slot v-if="view === 3" />
    <template v-else>
      <header>
        {{ sections[view]
        }}<button
          :title="['新增章节', '导入文献', '添加素材'][view]"
          @click="add"
        >
          <Plus :size="16" />
        </button>
      </header>
      <div class="scroll" v-if="view === 0">
        <button
          v-for="h in outline"
          :key="h.path + h.line + h.title"
          class="line"
          :title="h.title + ' · ' + h.path"
          :style="{ paddingLeft: 10 + h.level * 15 + 'px' }"
          :class="{ on: h === highlighted }"
          @click="emit('navigate', h)"
        >
          <small v-if="h.number">{{ h.number }}</small
          ><span>{{ h.title }}</span>
        </button>
        <button v-if="!outline.length" class="line" @click="view = 3">
          浏览工程文件
        </button>
      </div>
      <template v-else>
        <label
          ><Search :size="15" /><input
            v-model="query"
            :placeholder="'搜索' + sections[view]"
        /></label>
        <div class="scroll">
          <template v-if="view === 1"
            ><button
              class="line"
              v-for="key in completion.citations.filter(matches)"
              :key="key"
              :title="'插入引用 ' + key"
              @click="emit('cite', key)"
            >
              <span>{{ key }}</span
              ><Plus :size="13" /></button
          ></template>
          <template v-else
            ><button
              class="line"
              v-for="path in completion.assets.filter(
                (x) => matches(x) && isInsertableImagePath(x),
              )"
              :key="path"
              :title="path"
              @click="emit('image', path)"
            >
              <span>{{ path }}</span
              ><Plus :size="13" /></button
          ></template>
          <h4>{{ sections[view] }}库</h4>
          <article v-for="a in items.slice(0, count)" :key="a.id">
            <button class="title" :title="a.path" @click="emit('open', a)">
              <ResourcePreview
                v-if="view === 2 && ['图表', '图片'].includes(a.kind)"
                thumbnail
                :asset="a"
              />{{ a.name }}
            </button>
            <div>
              <button
                :title="'引用到 Agent · ' + a.name"
                @click="emit('attach', a)"
              >
                <Paperclip :size="14" />
              </button>
              <button @click="emit('insert', a)">
                <Plus :size="13" />{{
                  view === 1
                    ? "引用"
                    : isInsertableImagePath(a.path)
                      ? "插入"
                      : "复制到工程"
                }}
              </button>
            </div>
          </article>
          <button class="line" v-if="items.length > count" @click="count += 30">
            显示更多
          </button>
        </div></template
      >
      <footer>
        <span>{{ project.mainFile }}</span
        ><button title="收起面板" @click="view = -1">
          <ChevronLeft :size="15" />
        </button>
      </footer>
    </template>
  </aside>
  <dialog v-if="adding" v-modal class="choose-entry" @cancel="adding = false">
    <form
      @submit.prevent="
        if (heading.trim()) {
          emit('section', heading.trim());
          adding = false;
        }
      "
    >
      <h2>新增章节</h2>
      <input
        required
        v-model="heading"
        placeholder="章节标题"
        autofocus
      /><button type="submit">在当前文件插入章节</button
      ><button type="button" @click="adding = false">取消</button>
    </form>
  </dialog>
</template>
<style scoped>
.write-rail,
.writing-side {
  display: flex;
  flex-direction: column;
  flex: none;
  min-height: 0;
  background: var(--app-sidebar);
  border-right: 1px solid var(--app-border);
  color: var(--text);
}
.write-rail {
  gap: 9px;
  padding: 13px 7px;
}
.write-rail button {
  height: 36px;
  width: 36px;
  justify-content: center;
}
.writing-side {
  width: 208px;
  font-size: 13px;
}
.tree {
  width: 242px;
}
header,
footer,
label,
article div {
  display: flex;
  align-items: center;
  gap: 7px;
  justify-content: space-between;
}
header {
  font-size: 14px;
  font-weight: 600;
  padding: 9px 10px 9px 16px;
}
button {
  display: flex;
  gap: 9px;
  align-items: center;
  padding: 6px;
  border-radius: 7px;
  background: none;
  color: var(--text-muted);
  cursor: pointer;
}
button:hover {
  background: var(--surface-hover);
}
button[aria-pressed="true"],
.on {
  color: var(--focus);
  background: var(--tint);
}
.scroll {
  flex: 1;
  padding: 3px 9px;
  overflow: auto;
  min-height: 0;
}
.line {
  width: 100%;
  padding: 8px 10px;
  text-align: left;
  margin-bottom: 3px;
}
.line span,
footer span {
  flex: 1;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
small,
footer,
h4 {
  font-size: 12px;
  color: var(--text-subtle);
  font-weight: 400;
}
footer,
h4 {
  padding: 9px 10px;
}
label {
  margin: 0 10px 10px;
  padding: 6px 8px;
  border: 1px solid var(--app-border);
  border-radius: 7px;
  background: var(--bg);
}
input {
  min-width: 0;
  width: 100%;
  background: transparent;
}
article {
  padding: 6px 2px;
  border-bottom: 1px solid var(--app-border);
}
article div button {
  color: var(--focus);
  gap: 4px;
  font-size: 12px;
}
.title {
  display: block;
  width: 100%;
  text-align: left;
  overflow-wrap: anywhere;
  color: var(--text);
  white-space: normal;
}
.title :deep(.preview) {
  height: 85px;
  margin-bottom: 6px;
}
</style>
