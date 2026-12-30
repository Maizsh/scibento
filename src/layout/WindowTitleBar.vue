<script setup lang="ts">
import { ref, onMounted, onUnmounted } from "vue";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { isMacOS } from "@/lib/platform";
import { report } from "@/composables/useResearch";
import { Button } from "@/components/ui/button";
import { Search, Minus, Copy, Square, X } from "lucide-vue-next";
defineProps<{ title: string; showSearch: boolean }>();
const palette = defineModel<boolean>("palette", { required: true });
const desktopRuntime = "__TAURI_INTERNALS__" in window;
const isMaximized = ref(false);
let appWindow: ReturnType<typeof getCurrentWindow> | null = null;
let stop: (() => void) | undefined;
onMounted(() => {
  if (desktopRuntime && !isMacOS) {
    appWindow = getCurrentWindow();
    void syncMaximizedState();
    void appWindow
      .onResized(() => {
        void syncMaximizedState();
      })
      .then((unlisten) => (stop = unlisten))
      .catch((error: unknown) => report(error));
  }
});
onUnmounted(() => stop?.());
async function syncMaximizedState() {
  if (!appWindow) {
    return;
  }
  try {
    isMaximized.value = await appWindow.isMaximized();
  } catch {
    isMaximized.value = false;
  }
}

async function minimizeWindow() {
  if (!appWindow) {
    return;
  }
  try {
    await appWindow.minimize();
  } catch (error) {
    report(error);
  }
}

async function toggleMaximizeWindow() {
  if (!appWindow) {
    return;
  }
  try {
    await appWindow.toggleMaximize();
    await syncMaximizedState();
  } catch (error) {
    report(error);
  }
}

async function closeWindow() {
  if (!appWindow) {
    return;
  }
  try {
    await appWindow.close();
  } catch (error) {
    report(error);
  }
}
</script>
<template>
  <header
    class="window-topbar"
    :class="{ macos: isMacOS }"
    data-tauri-drag-region
  >
    <div class="window-brand">
      <strong class="window-wordmark">{{ title }}</strong>
    </div>
    <Button
      v-if="showSearch"
      variant="ghost"
      size="icon-sm"
      type="button"
      class="topbar-icon-button"
      :aria-label="palette ? '关闭搜索' : '全局搜索'"
      :title="palette ? '关闭搜索' : '全局搜索'"
      :aria-expanded="palette"
      @click="palette = !palette"
    >
      <Search :size="15" aria-hidden="true" />
    </Button>
    <div class="window-drag-space" data-tauri-drag-region></div>
    <div v-if="!isMacOS" class="window-controls">
      <Button
        variant="ghost"
        size="icon"
        type="button"
        class="window-control"
        aria-label="最小化"
        title="最小化"
        @click="minimizeWindow"
      >
        <Minus :size="14" aria-hidden="true" />
      </Button>
      <Button
        variant="ghost"
        size="icon"
        type="button"
        class="window-control"
        :aria-label="isMaximized ? '还原窗口' : '最大化'"
        :title="isMaximized ? '还原窗口' : '最大化'"
        @click="toggleMaximizeWindow"
      >
        <Copy v-if="isMaximized" :size="12" aria-hidden="true" />
        <Square v-else :size="12" aria-hidden="true" />
      </Button>
      <Button
        variant="ghost"
        size="icon"
        type="button"
        class="window-control close-control"
        aria-label="关闭"
        title="关闭"
        @click="closeWindow"
      >
        <X :size="14" aria-hidden="true" />
      </Button>
    </div>
  </header>
</template>
<style scoped>
.window-topbar {
  z-index: 100;
  display: flex;
  grid-row: 1;
  grid-column: 1 / -1;
  align-items: center;
  min-width: 0;
  height: 36px;
  padding-left: 14px;
  border-bottom: 1px solid #292929;
  background: var(--app-sidebar);
  user-select: none;
}

.window-topbar.macos {
  padding-left: 84px;
  font-family: -apple-system, system-ui, sans-serif;
}

.window-brand {
  display: flex;
  flex: none;
  align-items: center;
  min-width: 0;
  padding: 0 4px;
  pointer-events: none;
}

.window-wordmark {
  color: #f5f5f5;
  font-size: 14px;
  font-weight: 720;
  line-height: 1;
}

.topbar-icon-button {
  flex: none;
  width: 28px;
  height: 28px;
  margin-left: 7px;
  padding: 0;
  border: 0;
  border-radius: 6px;
  background: transparent;
  color: #8f8f8f;
  box-shadow: none;
}

.topbar-icon-button:hover {
  background: #2c2c2c;
  color: #ededed;
}

.window-drag-space {
  flex: 1;
  align-self: stretch;
  min-width: 24px;
}

.window-controls {
  display: flex;
  flex: none;
  align-self: stretch;
}

.window-control {
  width: 46px;
  height: 36px;
  padding: 0;
  border: 0;
  border-radius: 0;
  background: transparent;
  color: #a4a4a4;
  box-shadow: none;
  transform: none;
}

.window-control:hover {
  background: #2e2e2e;
  color: #f4f4f4;
}

.window-control:active {
  transform: none;
}

.window-control.close-control:hover {
  background: #c42b1c;
  color: #fff;
}

.window-control:focus-visible {
  outline-offset: -2px;
}
</style>
