<script setup lang="ts">
import { cover, detail, state, type Version } from "./history";
import ResourcePreview from "../library/ResourcePreview.vue";
defineProps<{ items: Version[] }>();
</script>
<template>
  <div v-if="items.length" class="cards">
    <button v-for="v in items" :key="v.id" @click="detail = v.id">
      <ResourcePreview
        :asset="{
          ...cover(v),
          id: v.id,
          kind: v.kind === '图像' ? '图片' : v.kind,
          modified: v.started,
        }"
        :version="v.id"
        :detail="v.kind === '图像'"
      />
      <strong>{{ v.title }}</strong>
      <span>{{ v.kind }} · v{{ v.version }} · {{ v.files.length }} 个文件</span>
      <small :class="{ warn: v.files.some((f) => f.changed) }">{{
        state(v)
      }}</small>
    </button>
  </div>
</template>
<style scoped>
.cards {
  margin: 12px 0 20px;
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(min(194px, 100%), 1fr));
  gap: 12px;
}
button {
  display: grid;
  gap: 5px;
  min-width: 0;
  background: var(--bg);
  border: 1px solid var(--app-border);
  color: var(--text);
  padding: 9px;
  border-radius: 12px;
  text-align: left;
  cursor: pointer;
}
button:hover {
  border-color: var(--focus);
}
strong {
  font-size: 14px;
  margin-top: 6px;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
span,
small {
  font-size: 12px;
  color: var(--text-subtle);
}
.warn {
  color: var(--warning);
}
</style>
