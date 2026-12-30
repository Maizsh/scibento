<script setup lang="ts">
import { Files, BookOpen, Shapes, Settings2, FileText } from "lucide-vue-next";
import { home, library, type Tab } from "@/composables/useWorkspaceTabs";
import { papers, type Paper } from "@/composables/useWriting";
defineProps<{ current: Tab }>();
const emit = defineEmits<{ go: [t: Tab]; paper: [p: Paper]; settings: [] }>();
const links = [home, library("文献库"), library("素材库")];
</script>
<template>
  <aside class="rail">
    <div class="brand">
      <svg width="29" height="29" viewBox="0 0 32 32">
        <rect width="32" height="32" fill="#196750" rx="9" />
        <g
          stroke="white"
          stroke-width="1.65"
          fill="none"
          stroke-linejoin="round"
          stroke-linecap="round"
        >
          <path d="m6 12 10-5 10 5-10 5z" fill="white" />
          <path d="m6 16.5 10 5 10-5M6 21l10 5 10-5" />
        </g></svg
      >SciBento
    </div>
    <button
      v-for="(link, i) in links"
      :key="link.id"
      :class="{ chosen: current.id === link.id }"
      :title="link.title"
      @click="emit('go', link)"
    >
      <component :is="[Files, BookOpen, Shapes][i]" /><span>{{
        link.title
      }}</span
      ><small v-if="!i">{{ papers.length }}</small>
    </button>
    <div class="recent" v-if="papers.length">
      <h3>最近打开</h3>
      <button
        v-for="p in papers.filter((p) => p.available).slice(0, 5)"
        :key="p.path"
        :title="p.path"
        @click="emit('paper', p)"
      >
        <FileText /><span>{{ p.title }}</span>
      </button>
    </div>
    <button style="margin-top: auto" title="设置" @click="emit('settings')">
      <Settings2 />设置
    </button>
  </aside>
</template>
<style scoped>
.brand {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 12px 10px 21px;
  font-size: 19px;
  letter-spacing: -0.65px;
  font-weight: 650;
}
.rail .brand svg {
  width: 29px;
  height: 29px;
}
.rail button {
  width: 100%;
  justify-content: flex-start;
  text-align: left;
  padding: 10px 12px;
  font-size: 14px;
  gap: 12px;
}
.recent {
  margin: 13px 4px 0;
  border-top: 1px solid var(--app-border);
  overflow: auto;
}
h3 {
  font-size: 12px;
  font-weight: 500;
  color: var(--text-subtle);
  padding: 18px 10px 8px;
}
.recent button {
  font-size: 13px;
  padding: 8px;
  gap: 8px;
}
</style>
