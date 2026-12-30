<script setup lang="ts">
import { computed, ref, onMounted, watch } from "vue";
import { history, latest, refreshHistory, label, taskStatus } from "./history";
import { assets } from "@/composables/useResearch";
import ArtifactCards from "./ArtifactCards.vue";
const props = defineProps<{ scope: string; tasks: boolean }>();
const archived = ref(false);
const query = ref("");
const matches = (text: string) =>
  text.toLowerCase().includes(query.value.trim().toLowerCase());
const versions = computed(() =>
  latest(
    history.value.versions.filter(
      (v) =>
        (!props.scope || v.project === props.scope) &&
        v.archived === archived.value,
    ),
  ).filter((v) =>
    matches([v.title, v.kind, ...v.files.map((f) => f.path)].join(" ")),
  ),
);
const runs = computed(() =>
  history.value.runs.filter(
    (r) => (!props.scope || r.project === props.scope) && matches(r.prompt),
  ),
);
onMounted(refreshHistory);
watch(assets, () => void refreshHistory());
</script>
<template>
  <section>
    <div class="bar">
      <input
        v-model="query"
        type="search"
        :placeholder="tasks ? '搜索任务描述' : '搜索成果、类型或文件名'"
      /><label v-if="!tasks"
        ><input type="checkbox" v-model="archived" /> 已归档</label
      >
    </div>
    <template v-if="tasks">
      <details v-for="r in runs" :key="r.id">
        <summary>
          {{ new Date(r.started * 1000).toLocaleString() }} ·
          {{ taskStatus(r.status) }} ·
          {{ r.prompt.slice(0, 60) }}
        </summary>
        <p>{{ r.prompt }}</p>
        <p>{{ r.message }}</p>
        <code v-for="(step, i) in r.steps" :key="i"
          >{{ step.command || step.tool || step.type }} ·
          {{ taskStatus(step.status) }}</code
        >
        <p v-for="f in r.files" :key="f.role + f.path">
          {{ label[f.role] }} · {{ f.path }}
        </p>
        <ArtifactCards
          :items="history.versions.filter((v) => v.run === r.id)"
        />
      </details>
      <p v-if="!runs.length">暂无匹配的任务记录</p>
    </template>
    <template v-else>
      <ArtifactCards :items="versions" />
      <p v-if="!versions.length">
        暂无匹配成果。Agent 生成图片、数据或代码后，将自动保存在这里。
      </p>
    </template>
  </section>
</template>
<style scoped>
.bar {
  display: flex;
  align-items: center;
  gap: 14px;
}
input[type="search"] {
  flex: 1;
  min-width: 0;
  border-radius: 8px;
  padding: 9px;
  background: var(--surface);
  color: inherit;
}
details {
  border-bottom: 1px solid var(--app-border);
  padding: 14px 0;
}
summary {
  cursor: pointer;
}
p,
code {
  display: block;
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  color: var(--text-muted);
  margin: 12px 0;
}
</style>
