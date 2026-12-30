<script setup lang="ts">
import { destination } from "@/composables/useWriting";
import { vModal } from "@/composables/modal";
import {
  computed,
  ref,
  watch,
  nextTick,
  onActivated,
  onDeactivated,
} from "vue";
import { open as chooseFile } from "@tauri-apps/plugin-dialog";
import { invoke } from "@tauri-apps/api/core";
import {
  ArrowLeft,
  Ellipsis,
  Search,
  Star,
  FolderOpen,
  RefreshCw,
  Plus,
  Settings2,
  X,
  ArrowUpRight,
  AtSign,
  Archive,
} from "lucide-vue-next";
import {
  canLaunch,
  activeProjects,
  projects,
  assets,
  icons,
  editProject,
  loadCatalog,
  useSearch,
  updateAsset,
  scanning,
  report,
  sizeLabel,
  type Asset,
} from "@/composables/useResearch";
import ProjectFiles from "./ProjectFiles.vue";

const bundle = ref<Asset>();
const bundleScope = computed(() =>
  activeProjects.value.find(
    (p) =>
      bundle.value?.projects.includes(p.id) &&
      (bundle.value.path === p.root || physical(bundle.value, p.root)),
  ),
);
import ArtifactLibrary from "../artifacts/ArtifactLibrary.vue";
import ResourcePreview from "./ResourcePreview.vue";
import WorkCards from "./WorkCards.vue";
import {
  work,
  preference,
  change,
  norm,
  type WorkItem,
} from "@/composables/useProjectWork";
import { history, detail } from "../artifacts/history";
const more = ref(false),
  shortcuts = ref(false);
const linked = computed(() => {
  const map = new Map<string, string>();
  for (const v of history.value.versions) {
    if (
      v.archived ||
      !v.output_root ||
      (props.scope && props.scope !== v.project)
    )
      continue;
    for (const f of v.files)
      if (f.role === "output" && f.changed) {
        const path = norm(v.output_root) + "/" + norm(f.path);
        if (!map.has(path)) map.set(path, v.id);
      }
  }
  return map;
});
const shortcut = computed(() =>
  work.value.find(
    (w) => w.project === props.scope && w.path === item.value?.path,
  ),
);
const emit = defineEmits<{
  work: [w: WorkItem];
  "create-paper": [];
  organize: [];
  details: [];
  attach: [item: Asset];
  program: [item: Asset];
  open: [item: Asset];
  project: [id: string];

  many: [assets: Asset[]];
  navigate: [view: string];
}>();
const props = defineProps<{ scope: string; page: string; panel: boolean }>();
const { query, results } = useSearch();
const project = computed(() =>
  projects.value.find((p) => p.id === props.scope),
);
const materials = props.page === "素材库";
const literature = props.page === "文献库";
const browser = ref<HTMLElement>();
let previousScroll = 0;
const readingRevision = ref(0);
onDeactivated(() => {
  previousScroll = browser.value?.scrollTop || 0;
  quick.value = false;
  context.value = undefined;
  bundle.value = undefined;
});
onActivated(() => {
  readingRevision.value++;
  nextTick(() => {
    if (browser.value) browser.value.scrollTop = previousScroll;
  });
});
const reading = ref("");
const filter = ref(literature ? "文献" : "");
function progress(a: Asset) {
  const data = JSON.parse(
    localStorage.getItem(
      "paper.progress." +
        (a.external || localStorage.getItem("paper.path." + a.path)),
    ) || "null",
  );
  return data
    ? (data.page === data.total ? "已读" : "在读") +
        " · " +
        data.page +
        "/" +
        data.total
    : "未读";
}
const favorite = ref(props.page === "收藏");
const view = ref(0);
const sort = ref("最近修改");
const tab = ref(
  props.page === "科研成果"
    ? "results"
    : props.page === "任务记录"
      ? "tasks"
      : "",
);
const overview = ref(props.page === "概览");
const selectedId = ref("");
const pickedFile = ref<Asset>();
const saved = computed(() =>
  assets.value.find((a) => a.id === selectedId.value),
);
const item = computed(
  () =>
    saved.value ||
    (pickedFile.value?.id === selectedId.value ? pickedFile.value : undefined),
);
function selectFile(a: Asset) {
  pickedFile.value = a;
  selectedId.value = a.id;
  selection.value = [a.id];
  tag.value = a.tags;
  emit("details");
}
const tag = ref("");
const limit = ref(80);
const members = computed(() =>
  assets.value.filter(
    (a) =>
      props.scope &&
      a.parents?.[props.scope] === item.value?.id &&
      !!item.value,
  ),
);
const mine = computed(() =>
  assets.value.filter(
    (a) =>
      !props.scope ||
      (a.projects.includes(props.scope) && !a.parents?.[props.scope]),
  ),
);
const counts = computed(() =>
  Object.keys(icons)
    .map((kind) => ({
      kind,
      n: mine.value.filter((a) => a.kind === kind).length,
    }))
    .filter((c) => c.n),
);
const filtered = computed(() => {
  if (literature) void readingRevision.value;
  let list = results.value.filter(
    (a) =>
      (!props.scope ||
        (a.projects.includes(props.scope) &&
          (!a.parents?.[props.scope] || query.value.trim()))) &&
      (!materials ||
        (!["latex", "slides"].includes(a.origin) &&
          a.kind !== "文献" &&
          !/\.(tex|pptx?)$/i.test(a.path) &&
          (!Object.keys(a.parents || {}).length || query.value.trim()))) &&
      (!filter.value || a.kind === filter.value) &&
      (!reading.value || progress(a).startsWith(reading.value)) &&
      (!favorite.value || a.favorite),
  );
  if (literature) {
    // A reader copy and a library original share a paper ID after opening.
    const originals = new Set(
      list
        .filter((a) => a.origin !== "paper")
        .map((a) => localStorage.getItem("paper.path." + a.path))
        .filter(Boolean),
    );
    list = list.filter(
      (a) => a.origin !== "paper" || !originals.has(a.external),
    );
  }
  if (view.value === 2) list.sort((a, b) => a.path.localeCompare(b.path));
  else if (sort.value === "名称")
    list.sort((a, b) => a.name.localeCompare(b.name));
  else if (sort.value === "大小") list.sort((a, b) => b.size - a.size);
  return list;
});
const visible = computed(() =>
  filtered.value.slice(0, overview.value ? 10 : limit.value),
);
function folder(a: Asset) {
  return a.path.replace(/[^\\/]+$/, "");
}
const selection = ref<string[]>([]),
  quick = ref(false);
const context = ref<{ x: number; y: number }>();
const chosen = computed(() =>
  filtered.value.filter((a) => selection.value.includes(a.id)),
);
watch(selectedId, (id) => {
  if (!id) {
    pickedFile.value = undefined;
    selection.value = [];
    quick.value = false;
    context.value = undefined;
  }
});
function preview() {
  if (item.value) quick.value = !quick.value;
}
function pick(a: Asset, e?: MouseEvent) {
  emit("details");
  const ids = visible.value.map((r) => r.id),
    from = ids.indexOf(selectedId.value),
    to = ids.indexOf(a.id);
  if (e?.shiftKey && from >= 0)
    selection.value = ids.slice(Math.min(from, to), Math.max(from, to) + 1);
  else if (e?.metaKey || e?.ctrlKey)
    selection.value = selection.value.includes(a.id)
      ? selection.value.filter((k) => k !== a.id)
      : [...selection.value, a.id];
  else selection.value = [a.id];
  selectedId.value = selection.value.includes(a.id)
    ? a.id
    : selection.value[0] || "";
  tag.value = item.value?.tags || "";
}
function menu(a: Asset, e: MouseEvent) {
  if (!selection.value.includes(a.id)) pick(a);
  else {
    selectedId.value = a.id;
    tag.value = a.tags;
  }
  context.value = {
    x: Math.min(e.clientX, window.innerWidth - 200),
    y: Math.max(0, Math.min(e.clientY, window.innerHeight - 244)),
  };
}
function drag(a: Asset, e: DragEvent) {
  if (!selection.value.includes(a.id)) pick(a);
  e.dataTransfer?.setData("sci-assets", selection.value.join(","));
}
async function drop(e: DragEvent) {
  const files = Array.from(e.dataTransfer?.files || []);
  if (!files.length || importing.value) return;
  importing.value = true;
  const failed: string[] = [];
  try {
    for (const file of files) {
      try {
        if (literature && !/\.pdf$/i.test(file.name))
          throw new Error("文献库仅接收 PDF");
        const bytes = await new Blob([
          props.scope,
          "\0",
          file.name,
          "\0",
          file,
        ]).arrayBuffer();
        await invoke("import_drop", bytes);
      } catch (err) {
        failed.push(file.name + " · " + String(err));
      }
    }
    await loadCatalog(true);
    report(
      "导入 " +
        (files.length - failed.length) +
        " 个副本" +
        (failed.length ? "，失败 " + failed.length + " 个：" + failed[0] : ""),
    );
  } finally {
    importing.value = false;
  }
}
function native(a: Asset, folder = false, editor = false) {
  void invoke("open_resource", { id: a.id, folder, editor }).catch(report);
}
function open(a: Asset) {
  if (a.origin === "bundle") {
    selectedId.value = "";
    bundle.value = a;
    context.value = undefined;
    return;
  }
  emit("open", a);
}
function link(a: Asset, id: string) {
  const links = a.projects.includes(id)
    ? a.projects.filter((v) => v !== id)
    : [...a.projects, id];
  void updateAsset(a, tag.value, a.favorite, links);
}
function physical(a: Asset, root: string) {
  return a.path.startsWith(root + "/") || a.path.startsWith(root + "\\");
}
watch([filter, reading, query, favorite, () => props.scope], () => {
  limit.value = 80;
  selectedId.value = "";
});
const importing = ref(false);
async function importFile(source?: string, scope = props.scope) {
  if (importing.value) return;
  importing.value = true;
  try {
    const path =
      source ||
      (await chooseFile({
        multiple: false,
        directory: false,
        filters: literature
          ? [{ name: "PDF", extensions: ["pdf"] }]
          : undefined,
      }));
    if (!path) return;
    await invoke("import_resource", { source: path, project: scope });
    await loadCatalog(true);
    report("已创建独立副本，原件保持不变");
  } catch (error) {
    report(error);
  } finally {
    importing.value = false;
  }
}
function dismiss() {
  if (context.value) {
    context.value = undefined;
    return true;
  }
  if (quick.value) {
    quick.value = false;
    return true;
  }
  if (item.value && !props.panel) {
    selectedId.value = "";
    return true;
  }
  return false;
}
defineExpose({ preview, item, dismiss });
</script>
<template>
  <section
    class="library"
    :class="{ focused: literature || materials }"
    @dragover.prevent
    @drop.prevent="drop"
  >
    <div class="browser" ref="browser">
      <header>
        <div class="heading">
          <h1>
            {{ project?.name || page }}
          </h1>
        </div>
        <button
          v-if="(project && !overview) || tab"
          title="返回概览"
          @click="emit('navigate', project ? '概览' : '资源库')"
        >
          <ArrowLeft :size="16" />
        </button>
        <button
          v-if="project && page !== '项目文件'"
          title="项目文件"
          @click="emit('navigate', '项目文件')"
        >
          <FolderOpen :size="17" />
        </button>
        <button
          v-if="!literature && page !== '收藏'"
          :title="materials ? '旧版资料与收录设置' : '更多项目操作'"
          @click="more = !more"
        >
          <Ellipsis :size="17" />
        </button>
        <button
          v-if="project && overview"
          class="accent"
          @click="emit('create-paper')"
        >
          <Plus :size="14" />新建论文
        </button>
        <template
          v-if="
            !bundle && ['资源库', '资源', '文献库', '素材库'].includes(page)
          "
        >
          <button
            v-if="!literature && !materials"
            @click="emit('organize')"
            title="整理建议、收录规则和历史"
          >
            整理
          </button>
          <button
            title="重新扫描"
            aria-label="重新扫描"
            :disabled="scanning"
            @click="loadCatalog(true)"
          >
            <RefreshCw :size="16" :class="{ spin: scanning }" />
          </button>
          <button
            class="accent"
            :disabled="importing"
            :title="project ? '复制文件到项目根目录' : '复制文件到本地资源库'"
            @click="importFile()"
          >
            <Plus :size="14" />{{ literature ? "导入文献" : "添加素材" }}
          </button>
        </template>
      </header>
      <nav v-if="more && materials" @click="more = false">
        <button @click="emit('navigate', '资源库')">旧版资料库</button>
        <button
          v-for="p in activeProjects"
          :key="p.id"
          @click="emit('project', p.id)"
        >
          {{ p.name }}
        </button>
      </nav>
      <nav v-else-if="more" @click="more = false">
        <button v-if="project" @click="editProject(project)">
          <Settings2 :size="16" />编辑项目
        </button>
        <button v-if="project" @click="shortcuts = !shortcuts">
          管理快捷方式
        </button>
        <button v-if="overview" @click="emit('organize')">整理资源</button>
        <button @click="emit('navigate', '科研成果')">成果与版本</button>
        <button @click="emit('navigate', '任务记录')">任务记录</button>
        <button v-if="overview" @click="loadCatalog(true)">重新扫描</button>
      </nav>
      <dialog
        class="choose-entry"
        v-if="shortcuts"
        v-modal
        @cancel="shortcuts = false"
      >
        <h2>项目快捷方式</h2>
        <button
          v-for="w in work.filter((w) => w.project === scope)"
          :key="w.key"
          @click="change(w, { hidden: false, pinned: !preference(w).pinned })"
        >
          {{ w.name }} · {{ preference(w).pinned ? "取消固定" : "固定到侧栏" }}
        </button>
        <button @click="shortcuts = false">完成</button>
      </dialog>
      <template v-if="bundle && bundleScope">
        <button @click="bundle = undefined">返回资源列表</button>
        <ProjectFiles
          :key="bundle.id"
          :scope="bundleScope.id"
          :start="
            bundle.path === bundleScope.root
              ? ''
              : bundle.path
                  .slice(bundleScope.root.length + 1)
                  .split('\\')
                  .join('/') + '/'
          "
          @select="selectFile"
          @open="open"
          @clear="selectedId = ''"
        />
      </template>
      <ProjectFiles
        v-else-if="page === '项目文件'"
        :scope="scope"
        @select="selectFile"
        @open="open"
        @clear="selectedId = ''"
      />
      <ArtifactLibrary
        v-else-if="tab"
        :scope="scope"
        :tasks="tab === 'tasks'"
      />
      <template v-else>
        <template v-if="overview">
          <p v-if="project?.description" class="description">
            {{ project.description }}
          </p>
          <WorkCards :project="scope" @open="emit('work', $event)" />
          <div class="heading">
            <h2 class="grow">项目资源</h2>
            <button @click="emit('navigate', '资源')">查看全部 ›</button>
          </div>
          <nav>
            <button :class="{ on: !filter }" @click="filter = ''">全部</button
            ><button
              v-for="c in counts"
              :key="c.kind"
              :class="{ on: filter === c.kind }"
              @click="filter = c.kind"
            >
              {{ c.kind }}
            </button>
            <button @click="emit('navigate', '科研成果')">Agent 生成</button>
          </nav>
        </template>
        <template v-else>
          <div class="tools">
            <label class="search"
              ><Search :size="16" /><input
                v-model="query"
                type="search"
                placeholder="搜索名称、标签和正文"
                aria-label="搜索资源"
            /></label>
            <select v-if="literature" v-model="reading" aria-label="阅读状态">
              <option value="">全部进度</option>
              <option>未读</option>
              <option>在读</option>
              <option>已读</option>
            </select>
            <select v-else v-model="filter" aria-label="资源类型">
              <option value="">全部类型</option>
              <option
                v-for="k in Object.keys(icons).filter(
                  (k) => !materials || !['文献', '演示'].includes(k),
                )"
                :key="k"
              >
                {{ k }}
              </option>
            </select>
            <button
              v-if="page !== '收藏'"
              :class="{ on: favorite }"
              title="仅收藏"
              @click="favorite = !favorite"
            >
              <Star :size="16" :fill="favorite ? 'currentColor' : 'none'" />
            </button>
            <span class="result-count">{{ filtered.length }} 项</span>
            <button v-if="chosen.length && panel" @click="emit('many', chosen)">
              引用 {{ chosen.length }} 项
            </button>
            <select v-if="view !== 2" v-model="sort" aria-label="排序">
              <option>最近修改</option>
              <option>名称</option>
              <option>大小</option>
            </select>
            <select v-model="view" aria-label="资源布局">
              <option :value="0">列表</option>
              <option :value="1">网格</option>
              <option :value="2">按文件夹分组</option>
            </select>
          </div>
        </template>
        <div v-if="!visible.length && literature" class="empty">
          <FolderOpen :size="38" :stroke-width="1.3" />
          <h2>
            {{
              scanning
                ? "正在扫描文献…"
                : query || favorite || reading
                  ? "没有匹配的文献"
                  : "还没有文献"
            }}
          </h2>
          <p>
            {{
              query || favorite || reading
                ? "试试其他关键词或筛选条件"
                : "拖入 PDF，或导入本地文献。"
            }}
          </p>
        </div>
        <div v-else-if="!visible.length && page === '收藏'" class="empty">
          <Star :size="32" />
          <h2>{{ query || filter ? "没有匹配的收藏" : "暂无收藏" }}</h2>
          <p>
            {{
              query || filter
                ? "试试其他关键词或筛选条件"
                : "在资源详情中点击星标，即可在这里查看。"
            }}
          </p>
        </div>
        <div v-else-if="!visible.length && materials" class="empty">
          <h2>
            {{ query || filter || favorite ? "没有匹配的素材" : "暂无素材" }}
          </h2>
        </div>
        <div v-else-if="!visible.length" class="empty">
          <FolderOpen :size="38" :stroke-width="1.3" />
          <h2>
            {{
              scanning
                ? "正在扫描文件…"
                : mine.length
                  ? "没有匹配的资源"
                  : "在这里汇集你的科研材料"
            }}
          </h2>
          <p>
            {{
              mine.length
                ? "试试其他关键词或筛选条件"
                : project
                  ? "在项目文件中选择要收录的材料，或拖入文件副本。"
                  : "绑定已有课题目录，保留原来的文件结构。"
            }}
          </p>
          <button
            v-if="!mine.length && !project"
            class="accent"
            @click="editProject()"
          >
            <Plus :size="16" />添加科研项目
          </button>
          <button
            v-else-if="project && !mine.length"
            @click="emit('project', '')"
          >
            从全局资源库关联
          </button>
        </div>
        <div :class="{ gridview: view === 1 }">
          <template v-for="(a, i) in visible" :key="a.id">
            <p
              v-if="view === 2 && (!i || folder(visible[i - 1]) !== folder(a))"
              class="group"
            >
              <FolderOpen :size="15" />{{ folder(a) }}
            </p>
            <button
              class="asset"
              :class="{ selected: selection.includes(a.id) }"
              draggable="true"
              @dragstart="drag(a, $event)"
              @contextmenu.prevent="menu(a, $event)"
              :title="a.path"
              @click="pick(a, $event)"
              @dblclick="open(a)"
            >
              <ResourcePreview v-if="view === 1" :asset="a" /><component
                :is="icons[a.kind]"
                v-else
                :size="18"
              />
              <span class="name"
                >{{ literature ? a.name.replace(/\.pdf$/i, "") : a.name
                }}<small v-if="a.tags">{{ a.tags }}</small></span
              >
              <small v-if="linked.has(norm(a.path))">Agent 生成</small>
              <Star
                v-if="a.favorite"
                :size="13"
                fill="currentColor"
                class="star"
              />
              <span v-if="view !== 1 || literature" class="muted">{{
                literature ? progress(a) : a.kind
              }}</span
              ><span v-if="view !== 1" class="date">{{
                new Date(a.modified).toLocaleDateString()
              }}</span>
            </button>
          </template>
        </div>
        <button
          v-if="!overview && filtered.length > limit"
          @click="limit += 80"
        >
          加载更多
        </button>
        <div
          v-if="
            page === '资源库' && !project && projects.some((p) => p.archived)
          "
          class="archives"
        >
          <h2>已归档</h2>
          <button
            v-for="p in projects.filter((p) => p.archived)"
            :key="p.id"
            @click="editProject(p)"
          >
            <Archive :size="15" />{{ p.name }} · 编辑
          </button>
        </div>
      </template>
    </div>
    <Teleport to="body"
      ><div
        v-if="context && item"
        class="pop-shade"
        @click="context = undefined"
        @contextmenu.prevent="context = undefined"
      >
        <div
          class="pop"
          :style="{ top: context.y + 'px', left: context.x + 'px' }"
        >
          <button @click="open(item)">打开</button
          ><button @click="preview">快速预览</button
          ><button @click="emit('many', chosen)">
            引用到 Agent · {{ chosen.length }}</button
          ><button @click="updateAsset(item, item.tags, !item.favorite)">
            {{ item.favorite ? "取消收藏" : "收藏" }}</button
          ><button @click="native(item)">系统应用打开</button
          ><button @click="native(item, true)">在文件夹显示</button>
        </div>
      </div>
      <div
        v-if="quick && item"
        class="pop-shade palette"
        @click.self="quick = false"
      >
        <section class="quick-view">
          <header>
            {{ item.name }}<button @click="quick = false"><X /></button>
          </header>
          <ResourcePreview :asset="item" detail />
        </section></div
    ></Teleport>
    <aside v-if="item && !panel">
      <header>
        <b class="grow">{{ saved ? "资源详情" : "文件详情" }}</b
        ><button
          v-if="saved"
          title="收藏"
          @click="updateAsset(item, item.tags, !item.favorite)"
        >
          <Star
            :size="16"
            :fill="item.favorite ? 'currentColor' : 'none'"
          /></button
        ><button title="关闭" @click="selectedId = ''"><X :size="17" /></button>
      </header>
      <ResourcePreview :asset="item" detail />
      <h2>{{ item.name }}</h2>
      <button
        v-if="(materials || literature) && item.origin !== 'bundle'"
        class="accent full"
        @click="destination = item"
      >
        {{ literature ? "插入引用" : "添加到论文" }}
      </button>
      <button
        v-if="linked.has(norm(item.path))"
        @click="detail = linked.get(norm(item.path))!"
      >
        版本与来源
      </button>
      <button
        v-if="shortcut"
        @click="
          change(shortcut, {
            hidden: false,
            pinned: !preference(shortcut).pinned,
          })
        "
      >
        {{ preference(shortcut).pinned ? "取消固定" : "固定到侧栏" }}
      </button>
      <p>
        {{ item.kind }} · {{ sizeLabel(item.size)
        }}<span v-if="saved">
          · {{ item.indexed ? "已索引正文" : "文件名索引" }}</span
        >
      </p>
      <p v-if="literature">
        {{ progress(item) }} ·
        {{
          item.projects
            .map((id) => activeProjects.find((p) => p.id === id)?.name)
            .filter(Boolean)
            .join("、") || "未关联项目"
        }}
      </p>
      <p
        v-if="item.summary"
        style="white-space: pre-line; overflow-wrap: anywhere"
      >
        {{ item.summary }}
      </p>
      <p v-if="item.suggested_tags">整理标签 · {{ item.suggested_tags }}</p>
      <p class="location">{{ item.path }}</p>
      <details v-if="members.length">
        <summary>成员程序（{{ members.length }}）</summary>
        <button
          v-for="child in members"
          :key="child.id"
          class="full"
          :title="child.path"
          @click="selectedId = child.id"
        >
          {{ child.name }}
        </button>
      </details>
      <button
        v-if="item.parents?.[scope]"
        class="full"
        @click="selectedId = item.parents[scope]"
      >
        返回主程序
      </button>
      <button
        v-if="chosen.length > 1"
        class="accent full"
        @click="emit('many', chosen)"
      >
        引用所选 {{ chosen.length }} 项
      </button>
      <button
        v-else-if="item.origin !== 'bundle'"
        class="accent full"
        @click="emit('attach', item)"
      >
        <AtSign :size="16" />交给 Agent
      </button>
      <div
        v-if="item.origin === 'bundle'"
        class="actions"
        style="flex-wrap: wrap"
      >
        <button
          v-if="!materials && chosen.length <= 1"
          class="accent full"
          @click="emit('program', item)"
        >
          在此目录新建对话
        </button>
        <button @click="open(item)">浏览文件</button>
        <button @click="native(item)">打开目录</button>
        <button @click="native(item, false, true)">VS Code</button>
      </div>
      <div v-else class="actions">
        <button @click="open(item)">
          {{ literature ? "打开阅读器" : "在工作区打开" }}
        </button>
        <button v-if="!canLaunch(item.path)" @click="native(item, false, true)">
          VS Code
        </button>
        <button v-else @click="native(item)">
          系统应用打开<ArrowUpRight :size="14" /></button
        ><button @click="native(item, true)">所在目录</button>
      </div>
      <select
        v-if="
          !materials &&
          !literature &&
          item.origin !== 'bundle' &&
          activeProjects.some((p) => !physical(item!, p.root))
        "
        aria-label="复制到项目"
        value=""
        :disabled="importing"
        @change="
          importFile(item.path, ($event.target as HTMLSelectElement).value);
          ($event.target as HTMLSelectElement).value = '';
        "
      >
        <option value="" disabled>复制到项目…</option>
        <option
          v-for="p in activeProjects"
          :key="p.id"
          :value="p.id"
          :disabled="physical(item, p.root)"
        >
          {{ p.name }}
        </option>
      </select>
      <template v-if="saved"
        ><h2>标签</h2>
        <form class="tools" @submit.prevent="updateAsset(item, tag)">
          <input v-model="tag" placeholder="例如 待投稿, 实验组" /><button>
            保存
          </button>
        </form>
        <details v-if="activeProjects.length">
          <summary>关联项目</summary>
          <p v-if="activeProjects.length">关联后，项目 Agent 可检索此资源。</p>
          <label v-for="p in activeProjects" :key="p.id" class="link"
            ><input
              type="checkbox"
              :checked="item.projects.includes(p.id)"
              :disabled="physical(item, p.root)"
              @change="link(item, p.id)"
            />{{ p.name }}</label
          >
        </details></template
      >
    </aside>
  </section>
</template>
<style scoped>
.library {
  display: flex;
  min-height: 0;
  min-width: 0;
  position: relative;
  color: var(--text);
  font-size: 13px;
  container-type: inline-size;
}
.browser {
  padding: 12px clamp(18px, 4%, 48px) 50px;
  flex: 1;
  overflow: auto;
  min-width: 0;
}
header,
.heading,
nav,
.tools,
.asset,
.actions,
.link,
.group,
.search,
button {
  display: flex;
  align-items: center;
  gap: 8px;
}
header,
.tools,
nav {
  flex-wrap: wrap;
  margin-bottom: 14px;
}
.heading,
.grow,
.name,
.search {
  flex: 1;
  min-width: 0;
}
h1,
h2,
p {
  margin: 0;
}
h1 {
  font-size: 23px;
  letter-spacing: -0.5px;
  font-weight: 600;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
h2 {
  font-weight: 600;
  font-size: 14px;
  margin: 18px 0 10px;
  overflow-wrap: anywhere;
}
.heading span,
.muted,
.date,
p {
  color: var(--text-subtle);
  font-size: 12px;
  line-height: 1.6;
}
.heading span,
.date {
  white-space: nowrap;
}
button,
select,
input {
  font: inherit;
  color: inherit;
  min-width: 0;
}
button,
select,
.search,
form input {
  background: var(--surface);
  border: 1px solid transparent;
  border-radius: 8px;
  padding: 7px 10px;
  cursor: pointer;
  justify-content: center;
}
button:hover,
select:hover {
  background: var(--surface-hover);
}
button.on,
.selected,
.selected:hover {
  background: color-mix(in srgb, var(--brand) 17%, transparent);
  color: var(--focus);
}
button.accent {
  background: var(--brand);
  color: white;
  font-weight: 550;
}
.accent:hover {
  background: var(--brand-hover);
}
.result-count {
  color: var(--text-muted);
  font-size: 12px;
}
.search {
  min-width: 150px;
}
.search input {
  flex: 1;
  outline: none;
  background: transparent;
  border: none;
}
form input {
  flex: 1;
  cursor: text;
}
.search:focus-within,
form input:focus {
  border-color: var(--focus);
}
.path {
  overflow: hidden;
  white-space: nowrap;
  text-overflow: ellipsis;
  margin: -9px 0 16px;
}
nav {
  flex-wrap: wrap;
  border-bottom: 1px solid var(--app-border);
  padding-bottom: 10px;
}
nav button,
.asset {
  background: transparent;
}
.description {
  white-space: pre-wrap;
  color: var(--text-muted);
  font-size: 14px;
}
.gridview {
  display: grid;
  gap: 10px;
  grid-template-columns: repeat(auto-fill, minmax(145px, 1fr));
  margin: 16px 0 26px;
}
.summary {
  margin: 16px 0 24px;
  color: var(--text-muted);
  line-height: 1.8;
}
.asset > svg:first-child,
.empty > svg {
  color: var(--focus);
}
.asset {
  justify-content: flex-start;
  width: 100%;
  gap: 13px;
  min-height: 46px;
  text-align: left;
  border-bottom: 1px solid var(--app-border);
  border-radius: 3px;
}
.asset:hover {
  border-radius: 8px;
}
.name,
.name small {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.name small {
  display: block;
  color: var(--text-subtle);
  font-size: 11px;
}
.date {
  width: 84px;
  text-align: right;
}
.star {
  color: var(--warning);
}
.gridview .asset {
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  gap: 8px;
  padding: 7px;
  border-radius: 9px;
  position: relative;
}
.gridview .star {
  position: absolute;
  right: 12px;
  top: 12px;
}
.group {
  margin: 18px 0 6px;
  overflow-wrap: anywhere;
}
aside {
  width: 260px;
  overflow: auto;
  padding: 16px;
  border-left: 1px solid var(--app-border);
  background: var(--bg);
}
aside .preview {
  height: 170px;
}
aside p {
  margin-bottom: 10px;
}
.location {
  overflow-wrap: anywhere;
  user-select: text;
}
.actions {
  flex-wrap: wrap;
  margin-top: 8px;
  gap: 5px;
}
.actions button {
  font-size: 12px;
  padding: 6px 8px;
}
.full {
  width: 100%;
}
.link {
  padding: 7px 0;
  overflow-wrap: anywhere;
}
.empty {
  display: flex;
  flex-direction: column;
  align-items: center;
  padding: 60px 8px;
  text-align: center;
}
.empty button {
  margin-top: 18px;
}
.archives button {
  margin-top: 6px;
}
@container (max-width:740px) {
  aside {
    position: absolute;
    inset: 0 0 0 auto;
    box-shadow: -10px 0 30px #0002;
    max-width: 100%;
  }
}
@container (max-width:520px) {
  .date,
  .heading span {
    display: none;
  }
  .tools,
  nav,
  header {
    flex-wrap: wrap;
  }
  .browser {
    padding: 12px;
  }
  .search {
    min-width: 110px;
  }
  h1 {
    font-size: 19px;
  }
}
.focused .browser {
  padding: 36px clamp(26px, 5%, 68px);
  max-width: 1180px;
  margin: 0 auto;
}
.focused h1 {
  font-size: 27px;
  font-weight: 650;
}
.focused .asset {
  min-height: 60px;
}
.focused header {
  margin-bottom: 18px;
}
.focused .asset .name {
  font-size: 14px;
}
.focused button.accent {
  background: var(--brand);
  color: white;
}
</style>
