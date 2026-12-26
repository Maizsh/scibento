<script setup lang="ts">
import { computed } from "vue";
import { GripVertical } from "lucide-vue-next";
import { Button } from "@/components/ui/button";
import { useWorkspaceLayoutContext } from "./context";

const props = defineProps<{
  windowId: string;
  label: string;
}>();

const layout = useWorkspaceLayoutContext();
const dragging = computed(() => layout.draggingId.value === props.windowId);
const title = computed(() => `${props.label}：拖动，或使用左右方向键移动`);

function handleKeydown(event: KeyboardEvent) {
  if (event.key === "ArrowLeft") {
    event.preventDefault();
    layout.moveByOffset(props.windowId, -1);
  } else if (event.key === "ArrowRight") {
    event.preventDefault();
    layout.moveByOffset(props.windowId, 1);
  }
}
</script>

<template>
  <Button
    variant="ghost"
    size="icon-xs"
    type="button"
    draggable="true"
    class="pane-drag-handle"
    :class="{ dragging }"
    :aria-label="label"
    aria-roledescription="可移动窗口"
    :title="title"
    @dragstart="layout.startDrag(windowId, $event)"
    @dragend="layout.endDrag()"
    @keydown="handleKeydown"
  >
    <GripVertical :size="14" aria-hidden="true" />
  </Button>
</template>

<style scoped>
.pane-drag-handle {
  flex: none;
  width: 24px;
  height: 24px;
  padding: 0;
  border: 0;
  border-radius: 6px;
  background: transparent;
  color: inherit;
  cursor: grab;
  opacity: 0.42;
  transition:
    background-color 140ms ease,
    color 140ms ease,
    opacity 140ms ease;
}

.pane-drag-handle:hover,
.pane-drag-handle:focus-visible {
  background: rgb(127 127 127 / 18%);
  opacity: 0.95;
}

.pane-drag-handle:active {
  cursor: grabbing;
}

.pane-drag-handle.dragging {
  cursor: grabbing;
  opacity: 0.25;
}
</style>
