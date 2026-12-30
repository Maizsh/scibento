<script setup lang="ts">
import { computed } from "vue";
import { CodeXml, FileText, Table2 } from "lucide-vue-next";
import { forProject, type WorkItem } from "@/composables/useProjectWork";
import ResourcePreview from "./ResourcePreview.vue";
const props = defineProps<{ project: string }>();
const emit = defineEmits<{ open: [item: WorkItem] }>();
const items = computed(() => forProject(props.project, true).slice(0, 3));
</script>
<template>
  <section v-if="items.length" class="continue">
    <h2>继续工作</h2>
    <div class="cards">
      <button
        v-for="w in items"
        :key="w.key"
        :title="w.path"
        @click="emit('open', w)"
      >
        <div class="art" :class="{ program: w.kind === '程序' }">
          <div v-if="w.paper" class="sheet">
            <FileText :size="16" /><strong>{{ w.name }}</strong
            ><i /><i />
          </div>
          <CodeXml v-else-if="w.kind === '程序'" :size="40" />
          <ResourcePreview
            v-else-if="w.asset && ['图表', '文献'].includes(w.kind)"
            :asset="w.asset"
            thumbnail
          />
          <Table2 v-else :size="33" />
        </div>
        <strong>{{ w.name }}</strong
        ><small
          >{{ w.kind
          }}{{ w.paper ? " · " + w.path.split(/[\\/]/).pop() : "" }}</small
        >
      </button>
    </div>
  </section>
</template>
<style scoped>
.continue {
  margin: 28px 0 32px;
  container-type: inline-size;
}
h2 {
  font-size: 15px;
  margin-bottom: 13px;
  font-weight: 600;
}
.cards {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: 14px;
}
button {
  border: 1px solid var(--app-border);
  border-radius: 12px;
  overflow: hidden;
  background: var(--bg);
  color: inherit;
  cursor: pointer;
  text-align: left;
  min-width: 0;
  transition: border-color 0.16s;
}
button:hover {
  border-color: var(--focus);
}
.art {
  display: grid;
  place-items: center;
  overflow: hidden;
  height: 115px;
  background: color-mix(in srgb, var(--focus) 10%, var(--surface));
  color: var(--focus);
}
.art.program {
  background: #263746;
  color: #91daca;
}
.art :deep(.preview) {
  height: 115px;
  width: 100%;
}
strong,
small {
  display: block;
  text-overflow: ellipsis;
  overflow: hidden;
  white-space: nowrap;
}
button > strong {
  padding: 12px 14px 0;
  font-size: 14px;
  font-weight: 550;
}
small {
  padding: 5px 14px 13px;
  color: var(--text-muted);
}
.sheet {
  width: 114px;
  height: 142px;
  background: white;
  transform: rotate(-6deg) translateY(16px);
  box-shadow: 0 2px 11px #0002;
  padding: 14px;
  color: #233a4a;
  font: 11px Georgia;
}
.sheet strong {
  margin: 7px 0;
}
.sheet i {
  display: block;
  background: repeating-linear-gradient(#bccace 0 1px, transparent 1px 4px);
  height: 26px;
  margin-top: 6px;
}
@container (max-width:490px) {
  .cards {
    grid-template-columns: 1fr;
  }
  .cards button {
    display: grid;
    grid-template-columns: 60px 1fr;
  }
  .art,
  .art :deep(.preview) {
    height: 58px;
    grid-row: span 2;
  }
  .sheet {
    transform: scale(0.4);
    transform-origin: top left;
  }
  .cards small {
    padding-block: 1px 10px;
  }
}
</style>
