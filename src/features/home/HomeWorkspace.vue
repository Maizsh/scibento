<script setup lang="ts">
import { computed, onMounted, ref } from "vue";
import {
  Plus,
  FolderOpen,
  Clock3,
  ArrowRight,
  Star,
  LayoutGrid,
  List,
  ChevronDown,
  Ellipsis,
  FileText,
} from "lucide-vue-next";
import {
  papers,
  refreshPapers,
  templates,
  updatePaper,
  type Paper,
} from "@/composables/useWriting";
import { stored } from "@/composables/useWorkspaceTabs";
import { vModal } from "@/composables/modal";
import PaperCover from "./PaperCover.vue";
import { mountains } from "./mountains";
const emit = defineEmits<{
  open: [p: Paper];
  create: [];
  browse: [];
  export: [p: Paper];
  rename: [p: Paper, name: string];
}>();
const list = stored("papers.list", false),
  alpha = stored("papers.alpha", false),
  stars = ref(false);
const lead = computed(() => papers.value.find((p) => p.available));
const shown = computed(() => {
  const rows = papers.value.filter((p) => !stars.value || p.star);
  return alpha.value
    ? rows.sort((a, b) => a.title.localeCompare(b.title, "zh"))
    : rows;
});
const selected = ref<Paper>(),
  name = ref("");
function options(p: Paper) {
  selected.value = p;
  name.value = p.title;
}
function rename() {
  if (!name.value.trim() || !selected.value) return;
  emit("rename", selected.value, name.value.trim());
  selected.value = undefined;
}
function time(t: number) {
  if (!t) return "未打开";
  const m = Math.floor((Date.now() - t) / 60000);
  return m < 1
    ? "刚刚"
    : m < 60
      ? m + " 分钟前"
      : m < 1440
        ? Math.floor(m / 60) + " 小时前"
        : new Date(t).toLocaleDateString("zh-CN");
}
onMounted(refreshPapers);
</script>
<template>
  <div class="writing-home">
    <div class="inside">
      <header>
        <h1>我的论文</h1>
        <div>
          <button class="edge" @click="emit('browse')">
            <FolderOpen />打开论文</button
          ><button class="primary" @click="emit('create')">
            <Plus />新建论文
          </button>
        </div>
      </header>
      <section class="hero" v-if="lead">
        <svg
          class="land"
          viewBox="0 0 660 250"
          preserveAspectRatio="none"
          v-html="mountains"
        />
        <div class="label"><Clock3 />继续写作</div>
        <h2 :title="lead.title">{{ lead.title }}</h2>
        <p>
          {{ lead.chapter ? "上次编辑　" + lead.chapter + "　·　" : ""
          }}{{ time(lead.last) }}
        </p>
        <button class="primary" @click="emit('open', lead)">
          继续写作<ArrowRight />
        </button>
      </section>
      <div class="between">
        <h2>
          {{ stars ? "已星标" : "全部论文" }} <small>{{ shown.length }}</small>
        </h2>
        <div>
          <button
            title="仅看星标"
            :class="{ on: stars }"
            @click="stars = !stars"
          >
            <Star /></button
          ><button title="切换排序" @click="alpha = !alpha">
            {{ alpha ? "按名称" : "最近编辑" }}<ChevronDown />
          </button>
          <button title="卡片视图" :class="{ on: !list }" @click="list = false">
            <LayoutGrid /></button
          ><button title="列表视图" :class="{ on: list }" @click="list = true">
            <List />
          </button>
        </div>
      </div>
      <div :class="list ? 'rows' : 'grid-papers'">
        <article
          v-for="(p, i) in shown"
          :key="p.path"
          @contextmenu.prevent="options(p)"
        >
          <button class="open-paper" :title="p.path" @click="emit('open', p)">
            <div v-if="!list" class="cover" :class="'tone' + (i % 5)">
              <PaperCover :paper="p" :key="p.external + ':' + p.last" />
            </div>
            <FileText v-else />
            <div class="meta">
              <strong>{{ p.title }}</strong
              ><small
                >{{ templates[p.template] || "LaTeX" }}　·　{{
                  p.available
                    ? time(p.last)
                    : p.relocatable
                      ? "主文件不可用 · 重新定位"
                      : "主文件不可用"
                }}</small
              >
            </div>
          </button>
          <button
            class="mark"
            :class="{ marked: p.star }"
            :title="p.star ? '取消星标' : '星标'"
            @click="updatePaper(p.path, { star: !p.star })"
          >
            <Star /></button
          ><button title="论文操作" @click="options(p)"><Ellipsis /></button>
        </article>
      </div>
      <p v-if="!shown.length" class="empty">
        {{ stars ? "暂无星标论文" : "打开已有 LaTeX 工程，或新建第一篇论文。" }}
      </p>
    </div>
    <dialog
      v-if="selected"
      v-modal
      class="choose-entry"
      @cancel="selected = undefined"
    >
      <form @submit.prevent="rename">
        <h2>论文操作</h2>
        <input v-model="name" aria-label="显示名称" required /><button
          type="submit"
        >
          保存显示名称</button
        ><button
          v-if="selected.relocatable"
          type="button"
          @click="
            emit('open', selected);
            selected = undefined;
          "
        >
          重新定位主文件
        </button>
        <button
          v-if="selected.available"
          type="button"
          @click="
            emit('export', selected);
            selected = undefined;
          "
        >
          导出工程压缩包</button
        ><button type="button" @click="selected = undefined">取消</button>
      </form>
    </dialog>
  </div>
</template>
<style scoped>
.writing-home {
  overflow: auto;
  container-type: inline-size;
}
.inside {
  max-width: 1180px;
  padding: 36px clamp(24px, 5cqw, 68px) 55px;
  margin: auto;
}
button,
header,
.between,
.label,
header > div,
.between > div {
  display: flex;
  align-items: center;
  gap: 8px;
}
header,
.between {
  justify-content: space-between;
}
.writing-home :deep(svg:not(.land)) {
  width: 17px;
  height: 17px;
  flex: none;
  stroke-width: 1.7;
}
h1 {
  font-size: 27px;
  letter-spacing: -0.65px;
  font-weight: 650;
}
h2 {
  font-size: 18px;
  font-weight: 600;
}
button {
  border-radius: 7px;
  padding: 8px;
  color: var(--text-muted);
  cursor: pointer;
}
button:hover {
  background: var(--surface-hover);
}
.edge,
.primary {
  padding: 9px 15px;
  font-size: 14px;
  font-weight: 500;
}
.edge {
  border: 1px solid var(--app-border-strong);
  color: var(--text);
}
.primary {
  background: #176650;
  color: white;
}
.primary:hover {
  background: #11533f;
}
.hero {
  position: relative;
  isolation: isolate;
  border-radius: 16px;
  background: linear-gradient(110deg, #e7f1eb, #ecf4ef 55%, #d5e8dc);
  color: #183a31;
  overflow: hidden;
  margin-top: 24px;
  padding: 29px 33px 30px;
}
.land {
  position: absolute;
  inset: 0 0 0 auto;
  width: 65%;
  height: 100%;
  z-index: -1;
  mask-image: linear-gradient(90deg, transparent, #000 44%);
}
.hero h2,
.hero p,
strong {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.hero h2 {
  font-size: clamp(21px, 2.35cqw, 28px);
  letter-spacing: -0.4px;
  margin: 14px 0 7px;
  max-width: 78%;
}
.hero p {
  color: #506d61;
  max-width: 80%;
}
.hero .primary {
  margin-top: 24px;
  gap: 18px;
}
.label {
  font-weight: 600;
  color: #286d55;
}
:global(.dark) .hero {
  background: #19392f;
  color: #e6f7ed;
}
:global(.dark) .hero :is(p, .label) {
  color: #bee6d7;
}
.between {
  margin: 30px 0 16px;
}
.between > div {
  gap: 3px;
}
.on {
  background: var(--tint);
  color: var(--focus);
}
small {
  font-size: 12px;
  color: var(--text-muted);
  font-weight: 400;
}
.grid-papers {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: 20px;
}
article {
  position: relative;
  overflow: hidden;
  border: 1px solid var(--app-border);
  border-radius: 12px;
}
article:hover {
  box-shadow: 0 6px 26px #1d322511;
}
.open-paper {
  text-align: left;
  display: block;
  width: 100%;
  padding: 0;
  color: var(--text);
}
.cover {
  height: clamp(156px, 17cqw, 214px);
  overflow: hidden;
  display: flex;
  justify-content: center;
  padding-top: 18px;
  background: #e1edea;
}
.tone1 {
  background: #e4eaf3;
}
.tone2 {
  background: #f1e9dd;
}
.tone3 {
  background: #e9e7f2;
}
.tone4 {
  background: #e2ede3;
}
.meta {
  padding: 14px 46px 14px 16px;
  min-width: 0;
}
strong {
  display: block;
  font-size: 15px;
  font-weight: 590;
  margin-bottom: 5px;
}
article button:last-child,
.mark {
  position: absolute;
  right: 9px;
  bottom: 30px;
}
.mark {
  top: 10px;
  bottom: auto;
  background: var(--bg);
  opacity: 0;
}
article:hover .mark,
.mark:focus,
.marked {
  opacity: 1;
}
.marked svg {
  fill: #deac45;
  color: #cc922f;
}
.rows article {
  border: none;
  border-bottom: 1px solid var(--app-border);
  border-radius: 0;
}
.rows .open-paper {
  display: flex;
  padding: 0 75px 0 10px;
}
.rows article button:last-child,
.rows .mark {
  top: 18px;
  bottom: auto;
}
.rows .mark {
  right: 50px;
  opacity: 1;
}
.empty {
  text-align: center;
  padding: 60px 0;
  color: var(--text-muted);
}
@container (max-width:810px) {
  .grid-papers {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
}
@container (max-width:560px) {
  .grid-papers {
    grid-template-columns: 1fr;
  }
  .inside {
    padding: 16px;
  }
  .hero {
    padding: 20px;
  }
  header {
    flex-wrap: wrap;
  }
  .hero h2 {
    max-width: 96%;
  }
}
</style>
