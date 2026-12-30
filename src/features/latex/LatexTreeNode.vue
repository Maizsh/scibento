<script setup lang="ts">
import { computed } from "vue";
import {
  ChevronRight,
  FileCode2,
  FileJson,
  FileText,
  Folder,
  FolderOpen,
  Image,
} from "lucide-vue-next";
import { fileExtension, parentDirectory } from "./fileTree";
import type { LatexFileNode } from "./types";

const props = defineProps<{
  node: LatexFileNode;
  selectedPaths: string[];
  expandedPaths: string[];
  mainFile: string;
  depth: number;
  searchActive: boolean;
  dropActive: boolean;
}>();

const emit = defineEmits<{
  select: [node: LatexFileNode, modifiers: { toggle: boolean; range: boolean }];
  context: [node: LatexFileNode, event: MouseEvent];
  "drag-start": [node: LatexFileNode, event: DragEvent];
}>();

const selected = computed(() => props.selectedPaths.includes(props.node.path));
const expanded = computed(
  () =>
    props.searchActive ||
    (props.node.kind === "folder" &&
      props.expandedPaths.includes(props.node.path)),
);
const isMain = computed(() => props.node.path === props.mainFile);
const protectedEntry = computed(
  () =>
    isMain.value ||
    (props.node.kind === "folder" &&
      props.mainFile.startsWith(`${props.node.path}/`)),
);

const icon = computed(() => {
  if (props.node.kind === "folder") {
    return expanded.value ? FolderOpen : Folder;
  }
  const extension = fileExtension(props.node.path);
  if (extension === "tex") {
    return FileCode2;
  }
  if (extension === "bib") {
    return FileJson;
  }
  if (["png", "jpg", "jpeg", "pdf", "eps"].includes(extension)) {
    return Image;
  }
  return FileText;
});

function handleClick(event: MouseEvent) {
  emit("select", props.node, {
    toggle: event.ctrlKey || event.metaKey,
    range: event.shiftKey,
  });
}

function handleDragStart(event: DragEvent) {
  if (protectedEntry.value) {
    event.preventDefault();
    return;
  }
  emit("drag-start", props.node, event);
}

function forwardSelect(
  node: LatexFileNode,
  modifiers: { toggle: boolean; range: boolean },
) {
  emit("select", node, modifiers);
}

function forwardContext(node: LatexFileNode, event: MouseEvent) {
  emit("context", node, event);
}

function forwardDragStart(node: LatexFileNode, event: DragEvent) {
  emit("drag-start", node, event);
}

</script>

<template>
  <div class="tree-node">
    <button
      class="tree-row"
      :class="{
        selected,
        folder: node.kind === 'folder',
        'drop-active': dropActive,
      }"
      :data-tree-path="node.path"
      :data-tree-kind="node.kind"
      :data-tree-directory="
        node.kind === 'folder' ? node.path : parentDirectory(node.path)
      "
      type="button"
      :draggable="!protectedEntry"
      :style="{ paddingLeft: `${depth * 12 + 5}px` }"
      :aria-expanded="node.kind === 'folder' ? expanded : undefined"
      :title="node.path"
      @click="handleClick"
      @contextmenu.prevent.stop="emit('context', node, $event)"
      @dragstart="handleDragStart"
    >
      <ChevronRight
        v-if="node.kind === 'folder'"
        :size="13"
        class="tree-chevron"
        :class="{ expanded }"
        aria-hidden="true"
      />
      <span v-else class="tree-chevron-spacer" aria-hidden="true"></span>
      <component :is="icon" :size="15" aria-hidden="true" />
      <span class="tree-label">{{ node.name }}</span>
      <span v-if="isMain" class="main-badge">主</span>
    </button>
    <div
      v-if="node.kind === 'folder' && expanded"
      class="tree-children"
      role="group"
    >
      <LatexTreeNode
        v-for="child in node.children"
        :key="child.path"
        :node="child"
        :selected-paths="selectedPaths"
        :expanded-paths="expandedPaths"
        :main-file="mainFile"
        :depth="depth + 1"
        :search-active="searchActive"
        :drop-active="dropActive"
        @select="forwardSelect"
        @context="forwardContext"
        @drag-start="forwardDragStart"
      />
    </div>
  </div>
</template>

<style scoped>
.tree-row {
  display: grid;
  grid-template-columns: 14px 17px minmax(0, 1fr) auto;
  align-items: center;
  gap: 5px;
  width: calc(100% - 8px);
  min-height: 29px;
  margin: 1px 4px;
  padding-right: 6px;
  border: 0;
  border-radius: 6px;
  background: transparent;
  color: var(--text-subtle);
  cursor: pointer;
  font-size: 12px;
  text-align: left;
  transition:
    background-color 120ms ease,
    color 120ms ease,
    box-shadow 120ms ease;
}

.tree-row:hover {
  background: var(--surface-strong);
  color: var(--text);
}

.tree-row.selected {
  background: var(--tint);
  color: var(--text);
}

.tree-row.drop-active {
  box-shadow: inset 0 0 0 1px #6d84ca;
  background: var(--tint);
  color: var(--text);
}

.tree-row.folder {
  color: var(--text-muted);
}

.tree-row[draggable="true"] {
  cursor: grab;
}

.tree-row[draggable="true"]:active {
  cursor: grabbing;
}

.tree-chevron {
  color: var(--text-subtle);
  transition: transform 130ms ease;
}

.tree-chevron.expanded {
  transform: rotate(90deg);
}

.tree-chevron-spacer {
  width: 13px;
}

.tree-label {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.main-badge {
  padding: 1px 4px;
  border: 1px solid var(--focus);
  border-radius: 4px;
  background: var(--tint);
  color: var(--focus);
  font-size: 9px;
  font-weight: 650;
}

@media (prefers-reduced-motion: reduce) {
  .tree-row,
  .tree-chevron {
    transition: none;
  }
}
</style>
