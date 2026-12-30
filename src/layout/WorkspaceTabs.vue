<script setup lang="ts">
import { ref, watch, onMounted, onBeforeUnmount } from "vue";
import {
  Pin,
  X,
  ArrowLeft,
  PanelLeft,
  Search,
  History,
  Plus,
  Sparkles,
  Ellipsis,
} from "lucide-vue-next";
import { icon, type Tab } from "@/composables/useWorkspaceTabs";
const props = defineProps<{
  tabs: Tab[];
  current: Tab;
  back: boolean;
  forward: boolean;
  panel: boolean;
  pending: number;
  busy: boolean;
  dirty: string[];
}>();
const emit = defineEmits<{
  go: [t: Tab];
  close: [t: Tab];
  others: [t: Tab];
  pin: [t: Tab];
  move: [id: string, t: Tab];
  travel: [back: boolean];
  panel: [];
  toggle: [];
  search: [];
  browse: [];
  history: [];
  more: [];
  home: [];
}>();
const menu = ref<{ t: Tab; x: number; y: number }>();
const strip = ref<HTMLElement>();
defineExpose({
  dismiss() {
    if (!menu.value) return false;
    menu.value = undefined;
    return true;
  },
});
function innerWidthSafe() {
  return window.innerWidth - 195;
}
// Keep the scroll local to the tab strip. scrollIntoView can move the whole WebView.
function revealCurrent() {
  const list = strip.value;
  const active = list?.querySelector('[aria-selected="true"]');
  if (!list || !active || !list.clientWidth) return;
  const bounds = list.getBoundingClientRect();
  const tab = active.getBoundingClientRect();
  if (tab.left < bounds.left) list.scrollLeft += tab.left - bounds.left;
  else if (tab.right > bounds.right)
    list.scrollLeft += tab.right - bounds.right;
}
function scrollTabs(event: WheelEvent) {
  const list = strip.value;
  if (!list || list.scrollWidth <= list.clientWidth) return;
  if (event.ctrlKey || event.metaKey || event.deltaX || !event.deltaY) return;
  event.preventDefault();
  const unit =
    event.deltaMode === 1 ? 16 : event.deltaMode === 2 ? list.clientWidth : 1;
  list.scrollLeft += event.deltaY * unit;
}
const observer = new ResizeObserver(revealCurrent);
onMounted(() => {
  if (strip.value) observer.observe(strip.value);
});
onBeforeUnmount(() => observer.disconnect());
watch(
  () => [props.current.id, ...props.tabs.map((t) => t.title)],
  revealCurrent,
  { flush: "post" },
);
</script>
<template>
  <nav class="tabbar">
    <button
      v-if="current.kind === 'home' || current.kind === 'library'"
      title="切换侧栏"
      @click="emit('toggle')"
    >
      <PanelLeft />
    </button>
    <button v-else title="返回我的论文" @click="emit('home')">
      <ArrowLeft />
    </button>
    <span
      v-if="current.kind === 'home' || current.kind === 'library'"
      class="crumb"
      >{{ current.title }}</span
    >
    <div class="strip" ref="strip" role="tablist" @wheel="scrollTabs">
      <button
        v-for="t in tabs.filter(
          (t) => !['home', 'library', 'slides'].includes(t.kind),
        )"
        :key="t.id"
        role="tab"
        :aria-selected="current.id === t.id"
        :title="t.title"
        :class="{ chosen: current.id === t.id }"
        :draggable="t.id !== 'home'"
        @dragstart="$event.dataTransfer?.setData('sci-tab', t.id)"
        @dragenter="
          $event.dataTransfer?.types.includes('sci-assets') &&
          ['writing', 'codex'].includes(t.kind) &&
          emit('go', t)
        "
        @dragover.prevent
        @drop.prevent="
          emit('move', $event.dataTransfer?.getData('sci-tab') || '', t)
        "
        @click="emit('go', t)"
        @mousedown.middle.prevent="emit('close', t)"
        @contextmenu.prevent="
          menu = {
            t,
            x: Math.min($event.clientX, innerWidthSafe()),
            y: $event.clientY,
          }
        "
      >
        <component :is="icon(t)" /><span>{{ t.title }}</span
        >{{ dirty.includes(t.id) ? "•" : ""
        }}<Pin v-if="t.pinned && t.id !== 'home'" /><X
          v-if="!t.pinned"
          @click.stop="emit('close', t)"
        />
      </button>
    </div>
    <button
      v-if="current.kind === 'writing'"
      title="打开其他论文"
      @click="emit('browse')"
    >
      <Plus />
    </button>
    <button title="搜索" @click="emit('search')">
      <Search /><span
        v-if="current.kind === 'home' || current.kind === 'library'"
        >搜索</span
      >
    </button>
    <button
      v-if="current.kind === 'writing'"
      title="版本历史"
      @click="emit('history')"
    >
      <History />
    </button>
    <button
      v-if="current.kind === 'writing'"
      title="更多操作"
      @click="emit('more')"
    >
      <Ellipsis />
    </button>
    <button
      class="agent-trigger"
      title="Agent 侧栏"
      :aria-expanded="panel"
      :class="{ chosen: panel }"
      @click="emit('panel')"
    >
      <Sparkles /> Agent <b v-if="pending" aria-label="待审批">{{ pending }}</b
      ><b v-else-if="busy" aria-label="任务运行中">●</b>
    </button>
    <div
      v-if="menu"
      class="pop-shade"
      @click="menu = undefined"
      @contextmenu.prevent="menu = undefined"
    >
      <div class="pop" :style="{ left: menu.x + 'px', top: menu.y + 'px' }">
        <button v-if="menu.t.id !== 'home'" @click="emit('pin', menu.t)">
          {{ menu.t.pinned ? "取消固定" : "固定标签" }}</button
        ><button :disabled="menu.t.pinned" @click="emit('close', menu.t)">
          关闭</button
        ><button @click="emit('others', menu.t)">关闭其他标签</button>
      </div>
    </div>
  </nav>
</template>

<style scoped>
.tabbar {
  padding: 0 14px;
  gap: 5px;
}
.crumb {
  padding: 0 15px;
  border-left: 1px solid var(--app-border);
  color: var(--text-muted);
  white-space: nowrap;
  max-width: 23%;
  overflow: hidden;
  text-overflow: ellipsis;
}
.tabbar .agent-trigger {
  margin-left: 6px;
  border: 1px solid var(--app-border);
  padding: 6px 12px;
  font-weight: 550;
  color: var(--text);
}
.agent-trigger svg {
  color: var(--focus);
}
</style>
