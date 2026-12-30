<script setup lang="ts">
import { ref, computed, watch, nextTick } from "vue";
import { Check, ChevronRight, LoaderCircle, X } from "lucide-vue-next";
import type { ActivityGroup } from "./permissions";
const props = defineProps<{ group: ActivityGroup }>();
const open = ref(!props.group.finished);
const list = ref<HTMLElement>();
let follow = true;
const labels: Record<string, string> = {
  fileChange: "编辑",
  commandExecution: "命令",
  webSearch: "搜索",
  imageGeneration: "绘图",
  review: "自动审核",
  mcpToolCall: "科研工具",
  dynamicToolCall: "工具",
  collabAgentToolCall: "协作",
};
const status: Record<string, string> = {
  approved: "通过",
  denied: "拒绝",
  timedOut: "超时",
  failed: "失败",
  interrupted: "已停止",
  aborted: "已取消",
  declined: "未批准",
};
const errors = computed(
  () =>
    props.group.items.filter((x) => x.status !== "approved" && status[x.status])
      .length,
);
function track() {
  const el = list.value;
  if (el) follow = el.scrollHeight - el.clientHeight - el.scrollTop < 12;
}
watch(
  () => props.group.finished,
  () => (open.value = false),
);
watch(
  () => [props.group.items.length, open.value],
  async () => {
    await nextTick();
    if (list.value && follow) list.value.scrollTop = list.value.scrollHeight;
  },
  { immediate: true },
);
</script>
<template>
  <section class="activity">
    <button :aria-expanded="open" @click="open = !open">
      <ChevronRight :size="14" :class="{ open }" />{{
        group.finished ? "执行记录" : "正在执行"
      }}
      · {{ group.items.length }}
      <span v-if="errors" class="warn">{{ errors }} 项未完成</span>
      <time v-if="group.finished"
        >{{
          Math.max(1, Math.round((group.finished - group.started) / 1000))
        }}
        秒</time
      >
    </button>
    <div
      v-if="open"
      ref="list"
      class="operations"
      @scroll="track"
      tabindex="0"
      aria-label="执行记录"
    >
      <div
        v-for="(step, i) in group.items"
        :key="i"
        :title="step.title"
        :class="{ warn: step.status !== 'approved' && status[step.status] }"
      >
        <LoaderCircle
          v-if="step.status === 'inProgress'"
          class="spin"
          :size="13"
        /><X
          v-else-if="step.status !== 'approved' && status[step.status]"
          :size="13"
        /><Check v-else :size="13" />
        <span>{{ labels[step.kind] || step.kind }}</span
        ><code>{{ step.title }}</code
        ><span>{{ status[step.status] }}</span>
      </div>
    </div>
  </section>
</template>
<style scoped>
.activity {
  font-size: 12px;
  color: var(--text-muted);
  margin: 10px 0;
  border: 1px solid var(--app-border);
  border-radius: 10px;
  overflow: hidden;
  background: var(--surface);
}
button,
.operations div {
  display: flex;
  align-items: center;
  gap: 7px;
  padding: 6px 10px;
}
button {
  color: inherit;
  font: inherit;
  cursor: pointer;
  background: transparent;
  width: 100%;
  border: none;
  padding-block: 9px;
}
button:hover {
  background: var(--surface-hover);
}
.open {
  transform: rotate(90deg);
}
time {
  margin-left: auto;
}
.operations {
  max-height: 172px;
  overflow: auto;
  overscroll-behavior: contain;
  border-top: 1px solid var(--app-border);
}
code {
  flex: 1;
  min-width: 0;
  white-space: nowrap;
  text-overflow: ellipsis;
  overflow: hidden;
  user-select: text;
}
.warn {
  color: var(--danger, #df7b55);
}
.spin {
  animation: rotate 1s linear infinite;
}
@keyframes rotate {
  to {
    transform: rotate(360deg);
  }
}
</style>
