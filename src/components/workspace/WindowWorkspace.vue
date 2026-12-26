<script setup lang="ts">
import {
  computed,
  onBeforeUnmount,
  onMounted,
  provide,
  reactive,
  ref,
  watch,
} from "vue";
import {
  WORKSPACE_LAYOUT_KEY,
  type WorkspaceDropHint,
  type WorkspaceWindowDefinition,
} from "./context";

interface SavedLayout {
  order?: unknown;
  weights?: unknown;
  activeId?: unknown;
}

interface ResizeState {
  leftId: string;
  rightId: string;
  startX: number;
  startLeft: number;
  pairWeight: number;
  totalWeight: number;
  workspaceWidth: number;
  minLeftWeight: number;
  minRightWeight: number;
}

const props = withDefaults(
  defineProps<{
    windows: WorkspaceWindowDefinition[];
    storageKey?: string;
    compactBreakpoint?: number;
    defaultActive?: string;
    hiddenIds?: string[];
  }>(),
  {
    storageKey: "",
    compactBreakpoint: 920,
    hiddenIds: () => [],
  },
);

const emit = defineEmits<{
  "update:hiddenIds": [ids: string[]];
}>();

const rootElement = ref<HTMLDivElement | null>(null);
const compact = ref(false);
const draggingId = ref<string | null>(null);
const dropHint = ref<WorkspaceDropHint | null>(null);
const draggingDivider = ref<string | null>(null);
const order = ref<string[]>(props.windows.map((window) => window.id));
const weights = reactive<Record<string, number>>({});
const activeId = ref(props.defaultActive ?? order.value[0] ?? "");
let resizeState: ResizeState | null = null;
let resizeObserver: ResizeObserver | null = null;

function clamp(value: number, min: number, max: number): number {
  return Math.min(max, Math.max(min, value));
}

function definitionFor(id: string): WorkspaceWindowDefinition | undefined {
  return props.windows.find((window) => window.id === id);
}

function normalizeWeights() {
  const ids = props.windows.map((window) => window.id);
  for (const window of props.windows) {
    const value = weights[window.id];
    if (!Number.isFinite(value) || value <= 0) {
      weights[window.id] = window.defaultWeight ?? 1;
    }
  }
  order.value = [
    ...order.value.filter((id) => ids.includes(id)),
    ...ids.filter((id) => !order.value.includes(id)),
  ];
  for (const window of props.windows) {
    if (!(window.id in weights)) {
      weights[window.id] = window.defaultWeight ?? 1;
    }
  }
  let total = props.windows.reduce((sum, window) => sum + weights[window.id], 0);
  if (!Number.isFinite(total) || total <= 0) {
    total = props.windows.length || 1;
    for (const window of props.windows) {
      weights[window.id] = 1;
    }
  }
  for (const window of props.windows) {
    weights[window.id] = (weights[window.id] / total) * 100;
  }
}

function readSavedLayout(): SavedLayout {
  if (!props.storageKey) {
    return {};
  }
  try {
    const raw = window.localStorage.getItem(props.storageKey);
    return raw ? (JSON.parse(raw) as SavedLayout) : {};
  } catch {
    return {};
  }
}

function initializeLayout() {
  const saved = readSavedLayout();
  const ids = props.windows.map((window) => window.id);
  const savedOrder = Array.isArray(saved.order)
    ? saved.order.filter(
        (id): id is string => typeof id === "string" && ids.includes(id),
      )
    : [];
  order.value = [...new Set(savedOrder)];
  for (const id of ids) {
    if (!order.value.includes(id)) {
      order.value.push(id);
    }
  }

  const savedWeights =
    typeof saved.weights === "object" && saved.weights !== null
      ? (saved.weights as Record<string, unknown>)
      : {};
  for (const window of props.windows) {
    const candidate = savedWeights[window.id];
    weights[window.id] =
      typeof candidate === "number" && Number.isFinite(candidate) && candidate > 0
        ? candidate
        : (window.defaultWeight ?? 1);
  }
  normalizeWeights();

  if (
    typeof saved.activeId === "string" &&
    order.value.includes(saved.activeId) &&
    !hiddenSet.value.has(saved.activeId)
  ) {
    activeId.value = saved.activeId;
  } else if (
    props.defaultActive &&
    order.value.includes(props.defaultActive) &&
    !hiddenSet.value.has(props.defaultActive)
  ) {
    activeId.value = props.defaultActive;
  } else {
    activeId.value = visibleWindows.value[0]?.id ?? "";
  }
}

function persistLayout() {
  if (!props.storageKey) {
    return;
  }
  try {
    const roundedWeights = Object.fromEntries(
      Object.entries(weights).map(([id, weight]) => [
        id,
        Math.round(weight * 1000) / 1000,
      ]),
    );
    window.localStorage.setItem(
      props.storageKey,
      JSON.stringify({
        order: order.value,
        weights: roundedWeights,
        activeId: activeId.value,
      }),
    );
  } catch {
    // Layout persistence is best-effort; interaction remains fully usable.
  }
}

const orderedWindows = computed(() =>
  order.value
    .map((id) => definitionFor(id))
    .filter((window): window is WorkspaceWindowDefinition => Boolean(window)),
);
const hiddenSet = computed(() => new Set(props.hiddenIds ?? []));
const visibleWindows = computed(() =>
  orderedWindows.value.filter((window) => !hiddenSet.value.has(window.id)),
);

const gridStyle = computed(() => {
  if (compact.value || visibleWindows.value.length <= 1) {
    return { gridTemplateColumns: "minmax(0, 1fr)" };
  }
  return {
    gridTemplateColumns: visibleWindows.value
      .map(
        (window) =>
          `minmax(${window.minWidth ?? 260}px, ${Math.max(1, weights[window.id] ?? 1)}fr)`,
      )
      .join(" "),
  };
});

function nextVisibleId(id: string): string {
  const ids = visibleWindows.value.map((window) => window.id);
  const index = ids.indexOf(id);
  return index >= 0 ? (ids[index + 1] ?? "") : "";
}

function activate(id: string) {
  if (!order.value.includes(id) || hiddenSet.value.has(id)) {
    return;
  }
  activeId.value = id;
  persistLayout();
}

function hideWindow(id: string) {
  if (!order.value.includes(id) || hiddenSet.value.has(id)) {
    return;
  }
  emit("update:hiddenIds", [...(props.hiddenIds ?? []), id]);
}

function showWindow(id: string) {
  if (!order.value.includes(id)) {
    return;
  }
  emit(
    "update:hiddenIds",
    (props.hiddenIds ?? []).filter((hiddenId) => hiddenId !== id),
  );
  activeId.value = id;
  persistLayout();
}

function startDrag(id: string, event: DragEvent) {
  if (compact.value || visibleWindows.value.length < 2) {
    event.preventDefault();
    return;
  }
  draggingId.value = id;
  dropHint.value = null;
  if (event.dataTransfer) {
    event.dataTransfer.effectAllowed = "move";
    event.dataTransfer.setData("text/plain", id);
  }
}

function endDrag() {
  draggingId.value = null;
  dropHint.value = null;
}

function moveByOffset(id: string, offset: number) {
  const visibleIds = visibleWindows.value.map((window) => window.id);
  const currentIndex = visibleIds.indexOf(id);
  if (currentIndex < 0 || visibleIds.length < 2) {
    return;
  }
  const nextIndex = clamp(currentIndex + offset, 0, visibleIds.length - 1);
  if (nextIndex === currentIndex) {
    return;
  }
  const nextOrder = [...order.value];
  const targetId = visibleIds[nextIndex];
  const currentOrderIndex = nextOrder.indexOf(id);
  nextOrder.splice(currentOrderIndex, 1);
  const targetOrderIndex = nextOrder.indexOf(targetId);
  nextOrder.splice(
    offset < 0 ? targetOrderIndex : targetOrderIndex + 1,
    0,
    id,
  );
  order.value = nextOrder;
  persistLayout();
}

function resolveDropSide(event: DragEvent): "before" | "after" {
  const target = event.currentTarget as HTMLElement;
  const bounds = target.getBoundingClientRect();
  return event.clientX < bounds.left + bounds.width / 2 ? "before" : "after";
}

function handleDragOver(targetId: string, event: DragEvent) {
  if (!draggingId.value || draggingId.value === targetId) {
    dropHint.value = null;
    return;
  }
  dropHint.value = {
    id: targetId,
    side: resolveDropSide(event),
  };
  if (event.dataTransfer) {
    event.dataTransfer.dropEffect = "move";
  }
}

function handleDragLeave(targetId: string, event: DragEvent) {
  const current = event.currentTarget as HTMLElement;
  const related = event.relatedTarget as Node | null;
  if (related && current.contains(related)) {
    return;
  }
  if (dropHint.value?.id === targetId) {
    dropHint.value = null;
  }
}

function handleDrop(targetId: string, event: DragEvent) {
  const sourceId =
    draggingId.value ?? event.dataTransfer?.getData("text/plain") ?? "";
  if (!sourceId || sourceId === targetId) {
    endDrag();
    return;
  }
  const side = dropHint.value?.id === targetId
    ? dropHint.value.side
    : resolveDropSide(event);
  const nextOrder = order.value.filter((id) => id !== sourceId);
  const targetIndex = nextOrder.indexOf(targetId);
  if (targetIndex < 0) {
    endDrag();
    return;
  }
  nextOrder.splice(side === "after" ? targetIndex + 1 : targetIndex, 0, sourceId);
  order.value = nextOrder;
  endDrag();
  persistLayout();
}

function totalWeight(): number {
  return visibleWindows.value.reduce(
    (sum, window) => sum + (weights[window.id] ?? 1),
    0,
  );
}

function weightBounds(leftId: string, rightId: string) {
  const workspaceWidth = Math.max(1, rootElement.value?.clientWidth ?? 1);
  const total = Math.max(1, totalWeight());
  const leftMin = definitionFor(leftId)?.minWidth ?? 260;
  const rightMin = definitionFor(rightId)?.minWidth ?? 260;
  return {
    workspaceWidth,
    total,
    minLeft: (leftMin / workspaceWidth) * total,
    minRight: (rightMin / workspaceWidth) * total,
  };
}

function startResize(event: PointerEvent, leftId: string, rightId: string) {
  if (compact.value) {
    return;
  }
  event.preventDefault();
  event.stopPropagation();
  const bounds = weightBounds(leftId, rightId);
  const pairWeight = weights[leftId] + weights[rightId];
  if (pairWeight <= bounds.minLeft + bounds.minRight) {
    return;
  }
  resizeState = {
    leftId,
    rightId,
    startX: event.clientX,
    startLeft: weights[leftId],
    pairWeight,
    totalWeight: bounds.total,
    workspaceWidth: bounds.workspaceWidth,
    minLeftWeight: bounds.minLeft,
    minRightWeight: bounds.minRight,
  };
  draggingDivider.value = `${leftId}:${rightId}`;
  window.addEventListener("pointermove", handleResizeMove);
  window.addEventListener("pointerup", endResize);
  window.addEventListener("pointercancel", endResize);
  document.body.style.cursor = "col-resize";
  document.body.style.userSelect = "none";
}

function handleResizeMove(event: PointerEvent) {
  const state = resizeState;
  if (!state) {
    return;
  }
  const pairPx = (state.pairWeight / state.totalWeight) * state.workspaceWidth;
  const deltaWeight =
    pairPx > 0 ? ((event.clientX - state.startX) / pairPx) * state.pairWeight : 0;
  const maxLeft = state.pairWeight - state.minRightWeight;
  if (maxLeft < state.minLeftWeight) {
    return;
  }
  const nextLeft = clamp(
    state.startLeft + deltaWeight,
    state.minLeftWeight,
    maxLeft,
  );
  weights[state.leftId] = nextLeft;
  weights[state.rightId] = state.pairWeight - nextLeft;
}

function endResize() {
  if (!resizeState) {
    return;
  }
  resizeState = null;
  draggingDivider.value = null;
  window.removeEventListener("pointermove", handleResizeMove);
  window.removeEventListener("pointerup", endResize);
  window.removeEventListener("pointercancel", endResize);
  document.body.style.cursor = "";
  document.body.style.userSelect = "";
  persistLayout();
}

function nudgeResize(
  event: KeyboardEvent,
  leftId: string,
  rightId: string,
  direction: -1 | 1,
) {
  const bounds = weightBounds(leftId, rightId);
  const pairWeight = weights[leftId] + weights[rightId];
  const maxLeft = pairWeight - bounds.minRight;
  if (maxLeft < bounds.minLeft) {
    return;
  }
  const stepPercent = event.shiftKey ? 5 : 2;
  const deltaWeight = (bounds.total * stepPercent) / 100;
  const nextLeft = clamp(
    weights[leftId] + deltaWeight * direction,
    bounds.minLeft,
    maxLeft,
  );
  weights[leftId] = nextLeft;
  weights[rightId] = pairWeight - nextLeft;
  persistLayout();
}

function resetPair(leftId: string, rightId: string) {
  const leftDefault = definitionFor(leftId)?.defaultWeight ?? 1;
  const rightDefault = definitionFor(rightId)?.defaultWeight ?? 1;
  const ratio = leftDefault / (leftDefault + rightDefault);
  const bounds = weightBounds(leftId, rightId);
  const pairWeight = weights[leftId] + weights[rightId];
  const maxLeft = pairWeight - bounds.minRight;
  if (maxLeft < bounds.minLeft) {
    return;
  }
  const nextLeft = clamp(
    pairWeight * ratio,
    bounds.minLeft,
    maxLeft,
  );
  weights[leftId] = nextLeft;
  weights[rightId] = pairWeight - nextLeft;
  persistLayout();
}

function separatorPosition(leftId: string, rightId: string): number {
  const total = weights[leftId] + weights[rightId];
  return total > 0 ? Math.round((weights[leftId] / total) * 100) : 50;
}

function resetLayout() {
  order.value = props.windows.map((window) => window.id);
  for (const window of props.windows) {
    weights[window.id] = window.defaultWeight ?? 1;
  }
  normalizeWeights();
  activeId.value =
    props.defaultActive && !hiddenSet.value.has(props.defaultActive)
      ? props.defaultActive
      : (visibleWindows.value[0]?.id ?? "");
  persistLayout();
}

provide(WORKSPACE_LAYOUT_KEY, {
  draggingId,
  dropHint,
  compact,
  startDrag,
  endDrag,
  moveByOffset,
});

watch(
  () => props.windows.map((window) => window.id).join("|"),
  () => {
    normalizeWeights();
    if (
      !order.value.includes(activeId.value) ||
      hiddenSet.value.has(activeId.value)
    ) {
      activeId.value = visibleWindows.value[0]?.id ?? "";
    }
  },
);

watch(
  () => (props.hiddenIds ?? []).join("|"),
  () => {
    if (hiddenSet.value.has(activeId.value)) {
      activeId.value = visibleWindows.value[0]?.id ?? "";
    }
    persistLayout();
  },
);

initializeLayout();

onMounted(() => {
  if (rootElement.value) {
    resizeObserver = new ResizeObserver((entries) => {
      compact.value =
        (entries[0]?.contentRect.width ?? 1000) < props.compactBreakpoint;
    });
    resizeObserver.observe(rootElement.value);
    compact.value = rootElement.value.clientWidth < props.compactBreakpoint;
  }
});

onBeforeUnmount(() => {
  resizeObserver?.disconnect();
  window.removeEventListener("pointermove", handleResizeMove);
  window.removeEventListener("pointerup", endResize);
  window.removeEventListener("pointercancel", endResize);
  document.body.style.cursor = "";
  document.body.style.userSelect = "";
});

defineExpose({ activate, hideWindow, showWindow, resetLayout });
</script>

<template>
  <div
    ref="rootElement"
    class="window-workspace"
    :class="{ compact, dragging: Boolean(draggingId) }"
  >
    <div
      v-if="compact"
      class="compact-switch"
      role="tablist"
      aria-label="工作区窗口"
    >
      <button
        v-for="window in visibleWindows"
        :key="window.id"
        type="button"
        role="tab"
        :aria-selected="activeId === window.id"
        :class="{ active: activeId === window.id }"
        @click="activate(window.id)"
      >
        {{ window.shortLabel ?? window.title }}
      </button>
    </div>

    <div class="workspace-grid" :style="gridStyle">
      <section
        v-for="window in orderedWindows"
        v-show="
          !hiddenSet.has(window.id) &&
          (!compact || activeId === window.id)
        "
        :key="window.id"
        class="workspace-tile"
        :class="{
          dragging: draggingId === window.id,
          'drop-before':
            dropHint?.id === window.id && dropHint.side === 'before',
          'drop-after':
            dropHint?.id === window.id && dropHint.side === 'after',
        }"
        :aria-label="window.title"
        @dragover.prevent="handleDragOver(window.id, $event)"
        @dragleave="handleDragLeave(window.id, $event)"
        @drop.prevent="handleDrop(window.id, $event)"
      >
        <slot
          :name="window.id"
          :window="window"
          :active="activeId === window.id"
        />

        <div
          v-if="
            !compact &&
            !hiddenSet.has(window.id) &&
            Boolean(nextVisibleId(window.id))
          "
          class="resize-divider"
          :class="{
            dragging:
              draggingDivider === `${window.id}:${nextVisibleId(window.id)}`,
          }"
          role="separator"
          aria-label="调整左右窗口宽度"
          aria-orientation="vertical"
          :aria-valuenow="separatorPosition(window.id, nextVisibleId(window.id))"
          aria-valuemin="0"
          aria-valuemax="100"
          tabindex="0"
          title="拖动调整宽度，双击复位"
          @pointerdown="
            startResize($event, window.id, nextVisibleId(window.id))
          "
          @dblclick="resetPair(window.id, nextVisibleId(window.id))"
          @keydown.left.prevent="
            nudgeResize($event, window.id, nextVisibleId(window.id), -1)
          "
          @keydown.right.prevent="
            nudgeResize($event, window.id, nextVisibleId(window.id), 1)
          "
        >
          <span></span>
        </div>
      </section>
    </div>
  </div>
</template>

<style scoped>
.window-workspace {
  display: grid;
  grid-template-rows: minmax(0, 1fr);
  width: 100%;
  height: 100%;
  min-width: 0;
  min-height: 0;
  overflow: hidden;
  background: var(--bg, #1e1e1e);
}

.window-workspace.compact {
  grid-template-rows: auto minmax(0, 1fr);
}

.compact-switch {
  display: grid;
  grid-auto-columns: minmax(0, 1fr);
  grid-auto-flow: column;
  gap: 4px;
  padding: 7px 12px;
  border-bottom: 1px solid var(--app-border, #343434);
  background: var(--surface, #242424);
}

.compact-switch button {
  min-height: 34px;
  border: 0;
  border-radius: 8px;
  background: transparent;
  color: var(--text-muted, #aaa);
  cursor: pointer;
  font-size: 13px;
  font-weight: 560;
}

.compact-switch button.active {
  background: var(--surface-hover, #373737);
  color: var(--text, #fff);
}

.workspace-grid {
  display: grid;
  width: 100%;
  height: 100%;
  min-width: 0;
  min-height: 0;
  overflow: hidden;
}

.workspace-tile {
  position: relative;
  display: grid;
  grid-template-rows: minmax(0, 1fr);
  min-width: 0;
  min-height: 0;
  transition: opacity 130ms ease;
}

.workspace-tile > :deep(*) {
  width: 100%;
  max-width: 100%;
  min-width: 0;
  min-height: 0;
  height: 100%;
}

.workspace-tile.dragging {
  opacity: 0.42;
}

.workspace-tile.drop-before::before,
.workspace-tile.drop-after::after {
  position: absolute;
  z-index: 40;
  top: 8px;
  bottom: 8px;
  width: 2px;
  border-radius: 999px;
  background: var(--brand, #5576e4);
  box-shadow: 0 0 0 3px rgb(85 118 228 / 18%);
  content: "";
  pointer-events: none;
}

.workspace-tile.drop-before::before {
  left: 5px;
}

.workspace-tile.drop-after::after {
  right: 5px;
}

.resize-divider {
  position: absolute;
  z-index: 35;
  top: 0;
  right: -4px;
  bottom: 0;
  display: grid;
  width: 8px;
  padding: 0;
  place-items: center;
  border: 0;
  background: transparent;
  cursor: col-resize;
  touch-action: none;
}

.resize-divider::before {
  position: absolute;
  top: 0;
  bottom: 0;
  left: 3px;
  width: 2px;
  background: var(--app-border, #333);
  content: "";
  opacity: 0.55;
  transition: background-color 140ms ease;
}

.resize-divider span {
  position: relative;
  width: 2px;
  height: 42px;
  border-radius: 999px;
  background: var(--text-subtle, #777);
  opacity: 0.6;
  transition:
    height 150ms ease,
    background-color 150ms ease;
  pointer-events: none;
}

.resize-divider:hover::before,
.resize-divider.dragging::before,
.resize-divider:focus-visible::before {
  background: var(--brand, #5576e4);
  opacity: 1;
}

.resize-divider:hover span,
.resize-divider.dragging span,
.resize-divider:focus-visible span {
  height: 62px;
  background: var(--brand-hover, #6682e3);
  opacity: 1;
}

@media (prefers-reduced-motion: reduce) {
  .workspace-tile,
  .resize-divider span,
  .resize-divider::before {
    transition-duration: 0.01ms;
  }
}
</style>
