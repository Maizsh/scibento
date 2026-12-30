<script setup lang="ts">
import {
  computed,
  nextTick,
  onBeforeUnmount,
  onMounted,
  ref,
} from "vue";
import { open } from "@tauri-apps/plugin-dialog";
import {
  ArchiveRestore,
  ArrowRight,
  Check,
  Clock3,
  Copy,
  FileCode2,
  Folder,
  FolderOpen,
  FolderPlus,
  HardDrive,
  LoaderCircle,
  MapPin,
  Search,
  X,
} from "lucide-vue-next";
import { Button } from "@/components/ui/button";
import type {
  LatexProjectSummary,
  LatexTemplate,
} from "./types";

const props = defineProps<{
  projects: LatexProjectSummary[];
  loading: boolean;
  busy: boolean;
  error: string;
}>();

const emit = defineEmits<{
  open: [projectId: string];
  "open-folder": [path: string];
  create: [
    request: {
      name: string;
      template: Exclude<LatexTemplate, "folder">;
      parentPath: string;
    },
  ];
  "import-archive": [path: string];
  "reveal-folder": [projectId: string];
}>();

const createOpen = ref(false);
const projectName = ref("");
const template = ref<Exclude<LatexTemplate, "folder">>("zh_article");
const parentPath = ref("");
const query = ref("");
const localError = ref("");
const selectingLocation = ref(false);
const nameInput = ref<HTMLInputElement | null>(null);
const projectMenu = ref<{
  x: number;
  y: number;
  project: LatexProjectSummary;
} | null>(null);
const notice = ref("");
let noticeTimer = 0;

const visibleProjects = computed(() => {
  const needle = query.value.trim().toLocaleLowerCase();
  if (!needle) {
    return props.projects;
  }
  return props.projects.filter(
    (project) =>
      project.name.toLocaleLowerCase().includes(needle) ||
      project.rootPath.toLocaleLowerCase().includes(needle),
  );
});

function errorMessage(error: unknown): string {
  if (typeof error === "string") {
    return error;
  }
  if (
    typeof error === "object" &&
    error !== null &&
    "message" in error &&
    typeof error.message === "string"
  ) {
    return error.message;
  }
  return "无法打开文件夹选择器";
}

function templateLabel(value: LatexTemplate): string {
  if (value === "folder") {
    return "本地文件夹";
  }
  if (value === "en_article") {
    return "英文模板";
  }
  return "中文模板";
}

function formatUpdated(timestamp: number): string {
  if (!timestamp) {
    return "尚未编辑";
  }
  return new Date(timestamp).toLocaleString("zh-CN", {
    month: "2-digit",
    day: "2-digit",
    hour: "2-digit",
    minute: "2-digit",
    hour12: false,
  });
}

function toggleCreate(force?: boolean) {
  createOpen.value = force ?? !createOpen.value;
  localError.value = "";
  if (createOpen.value) {
    void nextTick(() => nameInput.value?.focus());
  }
}

async function chooseExistingFolder() {
  if (props.busy) {
    return;
  }
  localError.value = "";
  try {
    const selected = await open({
      directory: true,
      multiple: false,
      title: "选择论文项目文件夹",
    });
    if (typeof selected === "string" && selected) {
      emit("open-folder", selected);
    }
  } catch (error) {
    localError.value = errorMessage(error);
  }
}

async function chooseParentFolder() {
  if (selectingLocation.value || props.busy) {
    return;
  }
  selectingLocation.value = true;
  localError.value = "";
  try {
    const selected = await open({
      directory: true,
      multiple: false,
      title: "选择新项目的保存位置",
    });
    if (typeof selected === "string" && selected) {
      parentPath.value = selected;
    }
  } catch (error) {
    localError.value = errorMessage(error);
  } finally {
    selectingLocation.value = false;
  }
}

async function importArchive() {
  if (props.busy) {
    return;
  }
  localError.value = "";
  try {
    const selected = await open({
      multiple: false,
      directory: false,
      filters: [{ name: "SciBento LaTeX 项目", extensions: ["zip"] }],
      title: "导入论文项目压缩包",
    });
    if (typeof selected === "string" && selected) {
      emit("import-archive", selected);
    }
  } catch (error) {
    localError.value = errorMessage(error);
  }
}

function submitCreate() {
  const name = projectName.value.trim();
  if (!name || !parentPath.value || props.busy) {
    localError.value = !name
      ? "请输入项目名称"
      : "请选择项目保存位置";
    return;
  }
  localError.value = "";
  emit("create", {
    name,
    template: template.value,
    parentPath: parentPath.value,
  });
}

function openProjectMenu(project: LatexProjectSummary, event: MouseEvent) {
  projectMenu.value = {
    x: Math.max(8, Math.min(event.clientX, window.innerWidth - 286)),
    y: Math.max(8, Math.min(event.clientY, window.innerHeight - 202)),
    project,
  };
}

function closeProjectMenu() {
  projectMenu.value = null;
}

function showNotice(message: string) {
  notice.value = message;
  if (noticeTimer) {
    window.clearTimeout(noticeTimer);
  }
  noticeTimer = window.setTimeout(() => {
    notice.value = "";
    noticeTimer = 0;
  }, 1800);
}

function openMenuProject() {
  const project = projectMenu.value?.project;
  closeProjectMenu();
  if (project) {
    emit("open", project.id);
  }
}

function revealMenuFolder() {
  const project = projectMenu.value?.project;
  closeProjectMenu();
  if (project) {
    emit("reveal-folder", project.id);
  }
}

async function copyMenuFolderPath() {
  const project = projectMenu.value?.project;
  closeProjectMenu();
  if (!project) {
    return;
  }
  try {
    await navigator.clipboard.writeText(project.rootPath);
    showNotice("已复制项目文件夹路径");
  } catch {
    localError.value = "无法复制项目文件夹路径";
  }
}

function handleDocumentPointerDown(event: PointerEvent) {
  if (
    projectMenu.value &&
    !(event.target as Element | null)?.closest(".project-context-menu")
  ) {
    closeProjectMenu();
  }
}

function handleWindowKeydown(event: KeyboardEvent) {
  if (event.key === "Escape") {
    closeProjectMenu();
  }
}

onMounted(() => {
  document.addEventListener("pointerdown", handleDocumentPointerDown);
  window.addEventListener("keydown", handleWindowKeydown);
});

onBeforeUnmount(() => {
  document.removeEventListener("pointerdown", handleDocumentPointerDown);
  window.removeEventListener("keydown", handleWindowKeydown);
  if (noticeTimer) {
    window.clearTimeout(noticeTimer);
  }
});
</script>

<template>
  <div class="latex-home">
    <div class="latex-home-inner">
      <header class="home-header">
        <div class="home-heading">
          <span class="home-kicker">论文写作</span>
          <h1>选择论文项目</h1>
          <p>继续已有项目，或把本地文件夹直接作为论文项目打开。</p>
        </div>
        <div class="home-actions">
          <Button
            size="sm"
            type="button"
            class="home-primary"
            :disabled="busy"
            @click="chooseExistingFolder"
          >
            <LoaderCircle v-if="busy" :size="15" class="spin" aria-hidden="true" />
            <FolderOpen v-else :size="15" aria-hidden="true" />
            打开项目文件夹
          </Button>
          <Button
            variant="outline"
            size="sm"
            type="button"
            class="home-secondary"
            :disabled="busy"
            :aria-expanded="createOpen"
            @click="toggleCreate()"
          >
            <FolderPlus :size="15" aria-hidden="true" />
            新建项目
          </Button>
          <Button
            variant="ghost"
            size="sm"
            type="button"
            class="home-ghost"
            :disabled="busy"
            @click="importArchive"
          >
            <ArchiveRestore :size="15" aria-hidden="true" />
            导入压缩包
          </Button>
        </div>
      </header>

      <form
        v-if="createOpen"
        class="create-project-panel"
        aria-label="新建论文项目"
        @submit.prevent="submitCreate"
      >
        <header class="create-project-heading">
          <div>
            <strong>新建项目</strong>
            <span>将在所选目录中创建同名文件夹并初始化模板</span>
          </div>
          <button
            type="button"
            aria-label="关闭新建项目"
            title="关闭"
            @click="toggleCreate(false)"
          >
            <X :size="15" aria-hidden="true" />
          </button>
        </header>
        <div class="create-project-grid">
          <label class="create-field">
            <span>项目名称</span>
            <input
              ref="nameInput"
              v-model="projectName"
              type="text"
              maxlength="80"
              autocomplete="off"
              placeholder="例如：毕业论文"
            />
          </label>
          <label class="create-field">
            <span>论文模板</span>
            <select v-model="template">
              <option value="zh_article">中文论文 · ctexart / Fandol</option>
              <option value="en_article">英文论文 · article</option>
            </select>
          </label>
          <div class="create-field location-field">
            <span>保存位置</span>
            <button
              type="button"
              class="location-picker"
              :title="parentPath || '选择保存位置'"
              :disabled="selectingLocation || busy"
              @click="chooseParentFolder"
            >
              <MapPin :size="14" aria-hidden="true" />
              <span>{{ parentPath || "选择本地文件夹" }}</span>
              <LoaderCircle
                v-if="selectingLocation"
                :size="13"
                class="spin"
                aria-hidden="true"
              />
              <FolderOpen v-else :size="14" aria-hidden="true" />
            </button>
          </div>
        </div>
        <div class="create-project-footer">
          <p v-if="localError || error" class="home-error" role="alert">
            {{ localError || error }}
          </p>
          <span v-else class="create-helper">
            项目创建后会直接进入写作工作区
          </span>
          <div class="create-project-actions">
            <button type="button" @click="toggleCreate(false)">取消</button>
            <button
              type="submit"
              class="primary"
              :disabled="busy || !projectName.trim() || !parentPath"
            >
              <LoaderCircle v-if="busy" :size="13" class="spin" aria-hidden="true" />
              <Check v-else :size="13" aria-hidden="true" />
              创建并打开
            </button>
          </div>
        </div>
      </form>

      <p v-else-if="localError || error" class="home-error standalone" role="alert">
        {{ localError || error }}
      </p>

      <section class="project-library" aria-label="已有论文项目">
        <header class="library-heading">
          <div>
            <strong>已有项目</strong>
            <span>{{ projects.length }} 个项目</span>
          </div>
          <label v-if="projects.length > 3" class="library-search">
            <Search :size="14" aria-hidden="true" />
            <input
              v-model="query"
              type="search"
              placeholder="搜索名称或路径"
              aria-label="搜索论文项目"
            />
            <button
              v-if="query"
              type="button"
              aria-label="清空搜索"
              title="清空搜索"
              @click="query = ''"
            >
              <X :size="13" aria-hidden="true" />
            </button>
          </label>
        </header>
        <p v-if="notice" class="home-notice" role="status">{{ notice }}</p>

        <div v-if="loading" class="project-loading" role="status">
          <LoaderCircle :size="20" class="spin" aria-hidden="true" />
          正在读取项目
        </div>

        <div v-else-if="visibleProjects.length" class="project-grid">
          <button
            v-for="project in visibleProjects"
            :key="project.id"
            type="button"
            class="project-tile"
            :disabled="busy"
            @click="emit('open', project.id)"
            @contextmenu.prevent.stop="openProjectMenu(project, $event)"
          >
            <span class="project-tile-icon" aria-hidden="true">
              <Folder v-if="project.isExternal" :size="19" />
              <FileCode2 v-else :size="19" />
            </span>
            <span class="project-tile-body">
              <span class="project-tile-title">
                <strong>{{ project.name }}</strong>
                <span class="project-source">{{ templateLabel(project.template) }}</span>
              </span>
              <span class="project-path" :title="project.rootPath">
                {{ project.rootPath }}
              </span>
              <span class="project-meta">
                <Clock3 :size="12" aria-hidden="true" />
                {{ formatUpdated(project.updatedAt) }}
              </span>
            </span>
            <ArrowRight :size="16" class="project-arrow" aria-hidden="true" />
          </button>
        </div>

        <div v-else class="project-empty">
          <HardDrive :size="24" aria-hidden="true" />
          <div>
            <strong>{{ query ? "没有匹配的项目" : "还没有论文项目" }}</strong>
            <span>
              {{ query ? "尝试其他名称或路径。" : "新建项目，或直接打开一个已有 LaTeX 文件夹。" }}
            </span>
          </div>
        </div>
      </section>
    </div>

    <div
      v-if="projectMenu"
      class="project-context-menu"
      role="menu"
      :style="{ left: `${projectMenu.x}px`, top: `${projectMenu.y}px` }"
      @pointerdown.stop
    >
      <div class="project-menu-heading">
        <FolderOpen :size="14" aria-hidden="true" />
        <span>项目文件夹</span>
      </div>
      <p class="project-menu-path" :title="projectMenu.project.rootPath">
        {{ projectMenu.project.rootPath }}
      </p>
      <span class="project-menu-divider" role="separator"></span>
      <button type="button" role="menuitem" @click="openMenuProject">
        <ArrowRight :size="14" aria-hidden="true" />
        打开项目
      </button>
      <button type="button" role="menuitem" @click="revealMenuFolder">
        <FolderOpen :size="14" aria-hidden="true" />
        在文件夹中显示
      </button>
      <button type="button" role="menuitem" @click="copyMenuFolderPath">
        <Copy :size="14" aria-hidden="true" />
        复制文件夹路径
      </button>
    </div>
  </div>
</template>

<style scoped>
.latex-home {
  width: 100%;
  height: 100%;
  min-width: 0;
  min-height: 0;
  overflow: auto;
  background: var(--bg);
  color: var(--text);
}

.latex-home-inner {
  width: min(1080px, calc(100% - 64px));
  margin: 0 auto;
  padding: 36px 0 48px;
}

.home-header {
  display: flex;
  align-items: flex-end;
  justify-content: space-between;
  gap: 28px;
  padding-bottom: 24px;
  border-bottom: 1px solid var(--app-border);
}

.home-heading {
  min-width: 0;
}

.home-kicker {
  display: block;
  margin-bottom: 7px;
  color: var(--focus);
  font-size: 11px;
  font-weight: 650;
  text-transform: uppercase;
}

.home-heading h1 {
  margin: 0;
  color: var(--text);
  font-size: 28px;
  font-weight: 630;
  line-height: 1.25;
}

.home-heading p {
  margin: 8px 0 0;
  color: var(--text-subtle);
  font-size: 13px;
  line-height: 1.6;
}

.home-actions {
  display: flex;
  align-items: center;
  gap: 8px;
  flex: none;
}

.home-primary,
.home-secondary,
.home-ghost {
  height: 34px;
  border-radius: 8px;
  font-size: 12px;
}

.home-primary {
  border: 1px solid var(--focus);
  background: var(--brand);
  color: #fff;
}

.home-primary:hover {
  background: var(--brand);
}

.home-secondary {
  border-color: var(--app-border-strong);
  background: var(--surface-strong);
  color: var(--text);
}

.home-secondary:hover {
  background: var(--surface-hover);
  color: var(--text);
}

.home-ghost {
  color: var(--text-muted);
}

.create-project-panel {
  margin-top: 18px;
  padding: 16px;
  border: 1px solid var(--app-border-strong);
  border-radius: 10px;
  background: var(--surface);
}

.create-project-heading,
.create-project-footer,
.library-heading {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 14px;
}

.create-project-heading strong {
  display: block;
  color: var(--text);
  font-size: 13px;
}

.create-project-heading span {
  display: block;
  margin-top: 3px;
  color: var(--text-subtle);
  font-size: 11px;
}

.create-project-heading > button {
  display: grid;
  width: 28px;
  height: 28px;
  padding: 0;
  place-items: center;
  border: 0;
  border-radius: 6px;
  background: transparent;
  color: var(--text-subtle);
  cursor: pointer;
}

.create-project-heading > button:hover {
  background: var(--surface-hover);
  color: var(--text);
}

.create-project-grid {
  display: grid;
  grid-template-columns: minmax(180px, 0.85fr) minmax(180px, 1fr) minmax(240px, 1.35fr);
  gap: 12px;
  margin-top: 14px;
}

.create-field {
  display: grid;
  gap: 6px;
  min-width: 0;
}

.create-field > span {
  color: var(--text-subtle);
  font-size: 11px;
  font-weight: 560;
}

.create-field input,
.create-field select,
.location-picker {
  width: 100%;
  height: 34px;
  min-width: 0;
  border: 1px solid var(--app-border-strong);
  border-radius: 7px;
  outline: none;
  background: var(--bg);
  color: var(--text);
  font-size: 12px;
}

.create-field input,
.create-field select {
  padding: 0 10px;
}

.create-field input:focus,
.create-field select:focus,
.location-picker:focus-visible {
  border-color: var(--focus);
  box-shadow: 0 0 0 2px rgb(86 111 180 / 18%);
}

.location-picker {
  display: flex;
  align-items: center;
  gap: 7px;
  padding: 0 9px;
  cursor: pointer;
  text-align: left;
}

.location-picker span {
  flex: 1;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.location-picker svg:first-child {
  flex: none;
  color: var(--focus);
}

.location-picker svg:last-child {
  flex: none;
  color: var(--text-subtle);
}

.create-project-footer {
  align-items: flex-end;
  margin-top: 14px;
}

.create-helper {
  color: var(--text-subtle);
  font-size: 11px;
}

.create-project-actions {
  display: flex;
  gap: 7px;
  margin-left: auto;
}

.create-project-actions button {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  height: 31px;
  padding: 0 12px;
  border: 1px solid var(--app-border-strong);
  border-radius: 7px;
  background: var(--surface-strong);
  color: var(--text-muted);
  cursor: pointer;
  font-size: 12px;
}

.create-project-actions button:hover:not(:disabled) {
  background: var(--surface-hover);
  color: var(--text);
}

.create-project-actions button.primary {
  border-color: var(--focus);
  background: var(--brand);
  color: #fff;
}

.create-project-actions button:disabled {
  opacity: 0.45;
  cursor: not-allowed;
}

.home-error {
  margin: 0;
  color: var(--latex-error);
  font-size: 12px;
  line-height: 1.5;
}

.home-error.standalone {
  margin-top: 12px;
  padding: 9px 11px;
  border: 1px solid var(--app-border-strong);
  border-radius: 7px;
  background: var(--latex-error-bg);
}

.project-library {
  margin-top: 26px;
}

.library-heading {
  min-height: 34px;
  margin-bottom: 12px;
}

.library-heading > div {
  display: flex;
  align-items: baseline;
  gap: 9px;
}

.library-heading strong {
  color: var(--text);
  font-size: 14px;
}

.library-heading span {
  color: var(--text-subtle);
  font-size: 11px;
}

.library-search {
  display: flex;
  align-items: center;
  gap: 6px;
  width: 220px;
  height: 31px;
  padding: 0 8px;
  border: 1px solid var(--app-border-strong);
  border-radius: 7px;
  background: var(--surface);
  color: var(--text-subtle);
}

.library-search input {
  flex: 1;
  min-width: 0;
  border: 0;
  outline: 0;
  background: transparent;
  color: var(--text);
  font-size: 12px;
}

.library-search button {
  display: grid;
  width: 20px;
  height: 20px;
  padding: 0;
  place-items: center;
  border: 0;
  border-radius: 4px;
  background: transparent;
  color: var(--text-subtle);
  cursor: pointer;
}

.home-notice {
  margin: -4px 0 10px;
  color: var(--latex-success);
  font-size: 11px;
}

.project-grid {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 10px;
}

.project-tile {
  display: grid;
  grid-template-columns: 38px minmax(0, 1fr) 18px;
  align-items: center;
  gap: 12px;
  min-width: 0;
  padding: 14px;
  border: 1px solid var(--app-border);
  border-radius: 9px;
  background: var(--surface);
  color: inherit;
  cursor: pointer;
  text-align: left;
  transition:
    border-color 140ms ease,
    background-color 140ms ease;
}

.project-tile:hover:not(:disabled) {
  border-color: var(--focus);
  background: var(--surface);
}

.project-tile:focus-visible {
  outline: 2px solid #6a83c8;
  outline-offset: 2px;
}

.project-tile:disabled {
  opacity: 0.52;
  cursor: wait;
}

.project-tile-icon {
  display: grid;
  width: 38px;
  height: 38px;
  place-items: center;
  border: 1px solid var(--focus);
  border-radius: 8px;
  background: var(--tint);
  color: var(--focus);
}

.project-tile-body {
  display: grid;
  gap: 5px;
  min-width: 0;
}

.project-tile-title {
  display: flex;
  align-items: center;
  gap: 8px;
  min-width: 0;
}

.project-tile-title strong {
  overflow: hidden;
  color: var(--text);
  font-size: 13px;
  font-weight: 600;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.project-source {
  flex: none;
  padding: 2px 5px;
  border: 1px solid var(--app-border-strong);
  border-radius: 4px;
  color: var(--focus);
  font-size: 9px;
  font-weight: 600;
}

.project-path {
  overflow: hidden;
  color: var(--text-subtle);
  font-size: 11px;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.project-meta {
  display: flex;
  align-items: center;
  gap: 5px;
  color: var(--text-subtle);
  font-size: 10px;
}

.project-arrow {
  color: var(--text-subtle);
  opacity: 0;
  transition:
    color 140ms ease,
    opacity 140ms ease,
    transform 140ms ease;
}

.project-tile:hover .project-arrow,
.project-tile:focus-visible .project-arrow {
  color: var(--focus);
  opacity: 1;
  transform: translateX(2px);
}

.project-loading,
.project-empty {
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 11px;
  min-height: 170px;
  border: 1px dashed var(--app-border-strong);
  border-radius: 10px;
  color: var(--text-subtle);
  font-size: 12px;
}

.project-empty strong,
.project-empty span {
  display: block;
}

.project-empty strong {
  color: var(--text-muted);
  font-size: 13px;
}

.project-empty span {
  margin-top: 4px;
  color: var(--text-subtle);
  font-size: 11px;
}

.project-context-menu {
  position: fixed;
  z-index: 1200;
  display: grid;
  width: 278px;
  padding: 6px;
  border: 1px solid var(--app-border-strong);
  border-radius: 9px;
  background: var(--surface-strong);
  box-shadow: 0 14px 38px rgb(0 0 0 / 46%);
}

.project-menu-heading {
  display: flex;
  align-items: center;
  gap: 7px;
  padding: 6px 7px 3px;
  color: var(--focus);
  font-size: 11px;
  font-weight: 650;
}

.project-menu-path {
  margin: 0 7px 6px;
  overflow: hidden;
  color: var(--text-subtle);
  font-size: 10px;
  line-height: 1.45;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.project-menu-divider {
  display: block;
  height: 1px;
  margin: 2px 4px 5px;
  background: var(--surface-hover);
}

.project-context-menu button {
  display: flex;
  align-items: center;
  gap: 8px;
  min-height: 31px;
  padding: 0 8px;
  border: 0;
  border-radius: 6px;
  background: transparent;
  color: var(--text);
  cursor: pointer;
  font-size: 12px;
  text-align: left;
}

.project-context-menu button:hover {
  background: var(--surface-hover);
  color: var(--text);
}

.spin {
  animation: spin 800ms linear infinite;
}

@keyframes spin {
  to {
    transform: rotate(360deg);
  }
}

@media (max-width: 900px) {
  .latex-home-inner {
    width: min(100% - 32px, 1080px);
    padding-top: 24px;
  }

  .home-header {
    align-items: flex-start;
    flex-direction: column;
  }

  .home-actions {
    flex-wrap: wrap;
  }

  .create-project-grid {
    grid-template-columns: 1fr;
  }

  .project-grid {
    grid-template-columns: 1fr;
  }
}

@media (prefers-reduced-motion: reduce) {
  .spin {
    animation-duration: 0.01ms !important;
  }

  .project-tile,
  .project-arrow {
    transition: none;
  }
}
</style>
