<script setup lang="ts">
import {
  computed,
  nextTick,
  onBeforeUnmount,
  onMounted,
  ref,
  watch,
} from "vue";
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { save } from "@tauri-apps/plugin-dialog";
import {
  ArrowLeft,
  Download,
  LoaderCircle,
  Presentation,
} from "lucide-vue-next";
import WindowWorkspace from "@/components/workspace/WindowWorkspace.vue";
import WorkspaceDragHandle from "@/components/workspace/WorkspaceDragHandle.vue";
import type { WorkspaceWindowDefinition } from "@/components/workspace/context";
import { buildPresentationPptx } from "./exportPptx";
import PresentationCanvas from "./PresentationCanvas.vue";
import PresentationCommentsPane from "./PresentationCommentsPane.vue";
import PresentationProjectHome from "./PresentationProjectHome.vue";
import PptxCanvas from "./PptxCanvas.vue";
import { parseSlidevMarkdown } from "./slidev";
import type {
  ParsedPresentation,
  ParsedSlideElement,
  PptxEditProposal,
  PptxElement,
  PresentationComment,
  PresentationEditResult,
  PresentationProject,
  PresentationSummary,
  PresentationTemplate,
} from "./types";

interface DeltaPayload {
  delta: string;
  kind: string;
  workspace_id?: string | null;
}

type CodexPermissionMode =
  | "default"
  | "read-only"
  | "workspace"
  | "danger-full-access";

const props = withDefaults(
  defineProps<{
    permissionMode?: CodexPermissionMode;
  }>(),
  {
    permissionMode: "default",
  },
);

const windowWorkspace = ref<InstanceType<typeof WindowWorkspace> | null>(null);
const commentsPane = ref<InstanceType<typeof PresentationCommentsPane> | null>(
  null,
);
const projects = ref<PresentationSummary[]>([]);
const homeVisible = ref(true);
const homeLoading = ref(true);
const homeBusy = ref(false);
const homeError = ref("");
const project = ref<PresentationProject | null>(null);
const markdown = ref("");
const parsed = ref<ParsedPresentation>({ slides: [], aspectRatio: "16/9" });
const parseError = ref("");
const activeSlideIndex = ref(0);
const selectedElement = ref<{
  slideIndex: number;
  elementId: string;
  elementIndex: number;
  label: string;
  text: string;
} | null>(null);
const comments = ref<PresentationComment[]>([]);
const editRunning = ref(false);
const codexStream = ref("");
const editError = ref("");
const proposalMarkdown = ref<string | null>(null);
const exporting = ref(false);
let unlistenDelta: UnlistenFn | null = null;

const presentationWindows = computed<WorkspaceWindowDefinition[]>(() => {
  const nativePptx = project.value?.template === "pptx";
  return [
    {
      id: "comments",
      title: "评论与消息",
      shortLabel: "消息",
      minWidth: 300,
      defaultWeight: 34,
    },
    {
      id: "slides",
      title: nativePptx ? "原生 PPTX 幻灯片" : "Slidev 幻灯片",
      shortLabel: "幻灯片",
      minWidth: 520,
      defaultWeight: 66,
    },
  ];
});

const slideCount = computed(() =>
  project.value?.template === "pptx"
    ? (project.value.pptxModel?.slides.length ?? 0)
    : parsed.value.slides.length,
);

function errorMessage(value: unknown): string {
  if (typeof value === "string") {
    return value;
  }
  if (
    typeof value === "object" &&
    value !== null &&
    "message" in value &&
    typeof value.message === "string"
  ) {
    return value.message;
  }
  return "演示项目操作失败";
}

function parseMarkdown() {
  if (project.value?.template === "pptx") {
    parseError.value = "";
    parsed.value = { slides: [], aspectRatio: "16/9" };
    return;
  }
  try {
    parsed.value = parseSlidevMarkdown(markdown.value, project.value?.rootPath);
    parseError.value = "";
    activeSlideIndex.value = Math.min(
      activeSlideIndex.value,
      Math.max(0, parsed.value.slides.length - 1),
    );
  } catch (error) {
    parseError.value = errorMessage(error);
    parsed.value = { slides: [], aspectRatio: "16/9" };
  }
}

watch(markdown, parseMarkdown);

function commentsStorageKey(projectId: string): string {
  return `scibento.presentationComments.${projectId}`;
}

function loadComments(projectId: string) {
  try {
    const raw = window.localStorage.getItem(commentsStorageKey(projectId));
    const parsedComments = raw ? JSON.parse(raw) : [];
    comments.value = Array.isArray(parsedComments) ? parsedComments : [];
  } catch {
    comments.value = [];
  }
}

watch(
  comments,
  (value) => {
    if (!project.value) {
      return;
    }
    window.localStorage.setItem(
      commentsStorageKey(project.value.id),
      JSON.stringify(value),
    );
  },
  { deep: true },
);

async function refreshProjects() {
  homeLoading.value = true;
  homeError.value = "";
  try {
    projects.value =
      await invoke<PresentationSummary[]>("list_presentation_projects");
  } catch (error) {
    homeError.value = errorMessage(error);
  } finally {
    homeLoading.value = false;
  }
}

async function openProjectFromHome(projectId: string) {
  if (homeBusy.value) {
    return;
  }
  homeBusy.value = true;
  homeError.value = "";
  try {
    const payload = await invoke<PresentationProject>(
      "open_presentation_project",
      { projectId },
    );
    project.value = payload;
    markdown.value = payload.slidesMarkdown;
    activeSlideIndex.value = 0;
    selectedElement.value = null;
    editRunning.value = false;
    codexStream.value = "";
    editError.value = "";
    proposalMarkdown.value = null;
    loadComments(payload.id);
    parseMarkdown();
    homeVisible.value = false;
  } catch (error) {
    homeError.value = errorMessage(error);
  } finally {
    homeBusy.value = false;
  }
}

async function createProject(request: {
  name: string;
  template: PresentationTemplate;
}) {
  if (homeBusy.value) {
    return;
  }
  homeBusy.value = true;
  homeError.value = "";
  try {
    const summary = await invoke<PresentationSummary>(
      "create_presentation_project",
      request,
    );
    projects.value.unshift(summary);
    homeBusy.value = false;
    await openProjectFromHome(summary.id);
  } catch (error) {
    homeError.value = errorMessage(error);
  } finally {
    homeBusy.value = false;
  }
}

async function importPptx(sourcePath: string) {
  if (homeBusy.value) {
    return;
  }
  homeBusy.value = true;
  homeError.value = "";
  try {
    const summary = await invoke<PresentationSummary>(
      "import_presentation_pptx",
      { sourcePath },
    );
    projects.value.unshift(summary);
    homeBusy.value = false;
    await openProjectFromHome(summary.id);
  } catch (error) {
    homeError.value = errorMessage(error);
  } finally {
    homeBusy.value = false;
  }
}

const emitWorkspace=defineEmits<{"open-existing":[id:string];"project-list":[]}>()
function returnHome() {
  emitWorkspace("project-list")
}

function selectSlide(index: number) {
  activeSlideIndex.value = Math.min(
    Math.max(0, index),
    Math.max(0, slideCount.value - 1),
  );
  selectedElement.value = null;
}

function selectElement(payload: {
  slideIndex: number;
  element: ParsedSlideElement;
}) {
  activeSlideIndex.value = payload.slideIndex;
  selectedElement.value = {
    slideIndex: payload.slideIndex,
    elementId: `slide-${payload.slideIndex}-element-${payload.element.index}`,
    elementIndex: payload.element.index,
    label: payload.element.label,
    text: payload.element.text,
  };
  void nextTick(() => commentsPane.value?.focusDraft());
}

function selectPptxElement(payload: {
  slideIndex: number;
  element: PptxElement;
}) {
  activeSlideIndex.value = payload.slideIndex;
  selectedElement.value = {
    slideIndex: payload.slideIndex,
    elementId: payload.element.id,
    elementIndex: payload.element.order,
    label: payload.element.type,
    text: payload.element.text ?? payload.element.name,
  };
  void nextTick(() => commentsPane.value?.focusDraft());
}

function syncPptxSelection(nextProject: PresentationProject) {
  const selected = selectedElement.value;
  if (
    !selected ||
    nextProject.template !== "pptx" ||
    !nextProject.pptxModel
  ) {
    return;
  }
  const element = nextProject.pptxModel.slides
    .find((slide) => slide.index === selected.slideIndex)
    ?.elements.find((item) => item.id === selected.elementId);
  if (!element) {
    selectedElement.value = null;
    return;
  }
  selectedElement.value = {
    ...selected,
    elementIndex: element.order,
    label: element.type,
    text: element.text ?? element.name,
  };
}

function addComment(text: string) {
  const selected = selectedElement.value;
  codexStream.value = "";
  editError.value = "";
  comments.value.push({
    id: `comment-${Date.now()}-${Math.random().toString(36).slice(2, 8)}`,
    slideIndex: selected?.slideIndex ?? activeSlideIndex.value,
    elementId: selected?.elementId ?? null,
    elementIndex: selected?.elementIndex ?? null,
    elementLabel: selected?.label ?? "整份演示文稿",
    elementText: selected?.text ?? "",
    text,
    resolved: false,
  });
}

function removeComment(id: string) {
  comments.value = comments.value.filter((comment) => comment.id !== id);
}

async function submitComments() {
  if (!project.value || editRunning.value) {
    return;
  }
  const unresolved = comments.value.filter((comment) => !comment.resolved);
  if (!unresolved.length) {
    return;
  }
  editRunning.value = true;
  editError.value = "";
  codexStream.value = "";
  proposalMarkdown.value = null;
  try {
    if (project.value.template === "pptx") {
      const proposal = await invoke<PptxEditProposal>("propose_pptx_edit", {
        request: {
          projectId: project.value.id,
          comments: unresolved.map((comment) => ({
            slideIndex: comment.slideIndex,
            elementId: comment.elementId,
            comment: comment.text,
          })),
          permissionMode: props.permissionMode,
        },
      });
      const editedTargets = new Set(
        proposal.edits.map((edit) => `${edit.slideIndex}:${edit.elementId}`),
      );
      if (proposal.edits.length) {
        const updated = await invoke<PresentationProject>("apply_pptx_edits", {
          projectId: project.value.id,
          edits: proposal.edits,
        });
        project.value = updated;
        syncPptxSelection(updated);
        const summaryIndex = projects.value.findIndex(
          (item) => item.id === updated.id,
        );
        if (summaryIndex >= 0) {
          projects.value.splice(summaryIndex, 1, {
            ...projects.value[summaryIndex],
            updatedAt: updated.updatedAt,
          });
        }
      }
      const repliedGeneralComments = new Set(
        unresolved
          .filter((comment) => comment.elementId === null)
          .map((comment) => comment.id),
      );
      comments.value = comments.value.map((comment) =>
        comment.resolved ||
        repliedGeneralComments.has(comment.id) ||
        editedTargets.has(`${comment.slideIndex}:${comment.elementId}`)
          ? { ...comment, resolved: true }
          : comment,
      );
      codexStream.value = proposal.summary;
      return;
    }
    const result = await invoke<PresentationEditResult>(
      "propose_presentation_edit",
      {
        request: {
          projectId: project.value.id,
          markdown: markdown.value,
          slideIndex: activeSlideIndex.value,
          comments: unresolved.map((comment) => ({
            slideIndex: comment.slideIndex,
            elementIndex: comment.elementIndex,
            elementLabel: comment.elementLabel,
            elementText: comment.elementText,
            comment: comment.text,
          })),
          permissionMode: props.permissionMode,
        },
      },
    );
    proposalMarkdown.value = result.markdown;
  } catch (error) {
    editError.value = errorMessage(error);
  } finally {
    editRunning.value = false;
  }
}

async function applyProposal() {
  if (!project.value || proposalMarkdown.value === null) {
    return;
  }
  const nextMarkdown = proposalMarkdown.value;
  try {
    const updatedAt = await invoke<number>("save_presentation_markdown", {
      projectId: project.value.id,
      markdown: nextMarkdown,
    });
    project.value = {
      ...project.value,
      slidesMarkdown: nextMarkdown,
      updatedAt,
    };
    const summaryIndex = projects.value.findIndex(
      (item) => item.id === project.value?.id,
    );
    if (summaryIndex >= 0) {
      projects.value.splice(summaryIndex, 1, {
        ...projects.value[summaryIndex],
        updatedAt,
      });
    }
    markdown.value = nextMarkdown;
    comments.value = comments.value.map((comment) =>
      comment.resolved ? comment : { ...comment, resolved: true },
    );
    proposalMarkdown.value = null;
    codexStream.value = "";
    await nextTick();
    windowWorkspace.value?.activate("slides");
  } catch (error) {
    editError.value = errorMessage(error);
  }
}

function rejectProposal() {
  proposalMarkdown.value = null;
  codexStream.value = "";
  editError.value = "";
}

function handleDelta(payload: DeltaPayload) {
  const workspaceId = project.value?.template === "pptx"
    ? `presentation-pptx-edit-${project.value.id.slice(0, 32)}`
    : project.value
      ? `presentation-edit-${project.value.id.slice(0, 36)}`
      : "";
  if (
    !editRunning.value ||
    payload.kind !== "assistant" ||
    !project.value ||
    payload.workspace_id !== workspaceId
  ) {
    return;
  }
  codexStream.value += payload.delta;
}

async function exportPptx() {
  if (!project.value || exporting.value) {
    return;
  }
  exporting.value = true;
  editError.value = "";
  try {
    const destination = await save({
      defaultPath: `${project.value.name}.pptx`,
      filters: [{ name: "PowerPoint 演示文稿", extensions: ["pptx"] }],
    });
    if (!destination) {
      return;
    }
    if (project.value.template === "pptx") {
      await invoke("export_presentation_pptx_copy", {
        projectId: project.value.id,
        destinationPath: destination,
      });
    } else {
      const bytes = await buildPresentationPptx(markdown.value);
      await invoke("save_presentation_export", {
        destinationPath: destination,
        bytes: Array.from(bytes),
      });
    }
  } catch (error) {
    editError.value = errorMessage(error);
  } finally {
    exporting.value = false;
  }
}

onMounted(() => {
  void refreshProjects();
  if ("__TAURI_INTERNALS__" in window) {
    void listen<DeltaPayload>("turn:delta", (event) => {
      handleDelta(event.payload);
    }).then((unlisten) => {
      unlistenDelta = unlisten;
    });
  }
});

onBeforeUnmount(() => {
  unlistenDelta?.();
});
defineExpose({ editRunning,pending:computed(()=>proposalMarkdown.value!==null),openProjectFromHome, importPptx, project, homeVisible, activeSlideIndex });
</script>

<template>
  <div class="presentation-workspace">
    <PresentationProjectHome
      v-if="homeVisible"
      :projects="projects"
      :loading="homeLoading"
      :busy="homeBusy"
      :error="homeError"
      @open="emitWorkspace('open-existing',$event)"
      @create="createProject"
      @import-pptx="importPptx"
    />

    <template v-else>
      <header class="presentation-toolbar">
        <button type="button" class="presentation-back" @click="returnHome">
          <ArrowLeft :size="15" />
          项目
        </button>
        <Presentation :size="17" aria-hidden="true" />
        <strong>{{ project?.name }}</strong>
        <span class="presentation-toolbar-meta">
          {{ slideCount }} 页 ·
          {{ project?.template === "pptx" ? "原生 PPTX" : "Slidev Markdown" }}
        </span>
        <span v-if="parseError" class="presentation-parse-error">{{ parseError }}</span>
        <div class="toolbar-spacer"></div>
        <button
          type="button"
          class="presentation-export"
          :disabled="exporting || Boolean(parseError)"
          @click="exportPptx"
        >
          <LoaderCircle v-if="exporting" :size="14" class="spin" />
          <Download v-else :size="14" />
          {{ exporting ? "正在导出" : "导出 PPTX" }}
        </button>
      </header>

      <WindowWorkspace
        ref="windowWorkspace"
        :windows="presentationWindows"
        storage-key="scibento.presentationWindowLayout"
        default-active="slides"
        :compact-breakpoint="900"
      >
        <template #comments>
          <PresentationCommentsPane
            ref="commentsPane"
            :comments="comments"
            :selected-element="selectedElement"
            :running="editRunning"
            :stream-text="codexStream"
            :error="editError"
            :proposal-markdown="proposalMarkdown"
            @add="addComment"
            @remove="removeComment"
            @submit="submitComments"
            @apply="applyProposal"
            @reject="rejectProposal"
            @update:proposal-markdown="proposalMarkdown = $event"
          >
            <template #drag-handle>
              <WorkspaceDragHandle window-id="comments" label="移动评论与消息窗口" />
            </template>
          </PresentationCommentsPane>
        </template>

        <template #slides>
          <div class="presentation-slide-window">
            <WorkspaceDragHandle
              window-id="slides"
              :label="project?.template === 'pptx' ? '移动原生 PPTX 窗口' : '移动 Slidev 窗口'"
            />
            <PptxCanvas
              v-if="project?.template === 'pptx' && project.pptxModel"
              :model="project.pptxModel"
              :active-slide-index="activeSlideIndex"
              :selected-element="selectedElement"
              :root-path="project.rootPath"
              @select-slide="selectSlide"
              @select-element="selectPptxElement"
            />
            <PresentationCanvas
              v-else
              :slides="parsed.slides"
              :active-slide-index="activeSlideIndex"
              :selected-element="selectedElement"
              :aspect-ratio="parsed.aspectRatio"
              @select-slide="selectSlide"
              @select-element="selectElement"
            />
          </div>
        </template>
      </WindowWorkspace>
    </template>
  </div>
</template>

<style scoped>
.presentation-workspace {
  display: flex;
  flex-direction: column;
  width: 100%;
  height: 100%;
  min-width: 0;
  min-height: 0;
  overflow: hidden;
  background: #181818;
  color: #e6e6e6;
}

.presentation-toolbar {
  display: flex;
  align-items: center;
  gap: 8px;
  flex: none;
  height: 42px;
  min-width: 0;
  padding: 0 10px;
  border-bottom: 1px solid #303030;
  background: #202020;
}

.presentation-back {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  height: 29px;
  padding: 0 8px;
  border: 0;
  border-radius: 7px;
  background: transparent;
  color: #a8a8a8;
  cursor: pointer;
  font-size: 11px;
}

.presentation-back:hover {
  background: #343434;
  color: #fff;
}

.presentation-toolbar > svg {
  flex: none;
  color: #9eb2ec;
}

.presentation-toolbar strong {
  overflow: hidden;
  font-size: 12px;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.presentation-toolbar-meta {
  color: #777;
  font-size: 10px;
  white-space: nowrap;
}

.presentation-parse-error {
  overflow: hidden;
  color: #e69a93;
  font-size: 10px;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.presentation-export {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  flex: none;
  height: 30px;
  padding: 0 10px;
  border: 1px solid #4c609d;
  border-radius: 7px;
  background: #2c3b64;
  color: #dce5ff;
  cursor: pointer;
  font-size: 10px;
  font-weight: 600;
}

.presentation-export:disabled {
  opacity: 0.4;
}

.presentation-workspace > :deep(.window-workspace) {
  flex: 1 1 auto;
  min-height: 0;
}

.presentation-slide-window {
  position: relative;
  width: 100%;
  height: 100%;
  min-width: 0;
  min-height: 0;
}

.presentation-slide-window > :deep(.pane-drag-handle) {
  position: absolute;
  z-index: 30;
  top: 7px;
  left: 186px;
}

.spin {
  animation: spin 0.9s linear infinite;
}

@keyframes spin {
  to {
    transform: rotate(360deg);
  }
}

@media (max-width: 780px) {
  .presentation-toolbar-meta {
    display: none;
  }
}
</style>
