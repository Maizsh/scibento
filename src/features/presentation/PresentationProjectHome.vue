<script setup lang="ts">
import { nextTick, ref } from "vue";
import { open } from "@tauri-apps/plugin-dialog";
import {
  Clock3,
  LoaderCircle,
  Plus,
  Presentation,
  Upload,
  X,
} from "lucide-vue-next";
import type {
  PresentationSummary,
  PresentationTemplate,
} from "./types";

const props = defineProps<{
  projects: PresentationSummary[];
  loading: boolean;
  busy: boolean;
  error: string;
}>();

const emit = defineEmits<{
  open: [projectId: string];
  create: [request: { name: string; template: PresentationTemplate }];
  "import-pptx": [path: string];
}>();

const createOpen = ref(false);
const name = ref("");
const template = ref<PresentationTemplate>("slides");
const nameInput = ref<HTMLInputElement | null>(null);

function toggleCreate() {
  createOpen.value = !createOpen.value;
  if (createOpen.value) {
    void nextTick(() => nameInput.value?.focus());
  }
}

function submit() {
  const value = name.value.trim();
  if (!value || props.busy) {
    return;
  }
  emit("create", { name: value, template: template.value });
  name.value = "";
  createOpen.value = false;
}

async function choosePptx() {
  if (props.busy) {
    return;
  }
  try {
    const selected = await open({
      multiple: false,
      directory: false,
      filters: [{ name: "PowerPoint 演示文稿", extensions: ["pptx"] }],
      title: "导入为原生 PPTX 项目",
    });
    if (typeof selected === "string" && selected) {
      emit("import-pptx", selected);
    }
  } catch {
    // The parent reports import errors; dialog cancellation stays silent.
  }
}

function formatTime(value: number): string {
  return new Date(value).toLocaleString("zh-CN", {
    month: "2-digit",
    day: "2-digit",
    hour: "2-digit",
    minute: "2-digit",
    hour12: false,
  });
}
</script>

<template>
  <div class="presentation-home">
    <div class="presentation-home-inner">
      <header class="presentation-home-header">
        <div>
          <span>PPT 与海报</span>
          <h1>选择演示项目</h1>
          <p>使用 Slidev Markdown 新建，或导入原生 PPTX 继续编辑。</p>
        </div>
        <div class="presentation-home-actions">
          <button
            type="button"
            class="presentation-secondary"
            :disabled="busy"
            @click="choosePptx"
          >
            <LoaderCircle v-if="busy" :size="15" class="spin" />
            <Upload v-else :size="15" aria-hidden="true" />
            导入 PPTX
          </button>
          <button type="button" class="presentation-primary" :disabled="busy" @click="toggleCreate">
            <Plus :size="15" aria-hidden="true" />
            新建项目
          </button>
        </div>
      </header>

      <form v-if="createOpen" class="presentation-create-form" @submit.prevent="submit">
        <div class="presentation-create-heading">
          <strong>新建演示项目</strong>
          <button type="button" aria-label="关闭" @click="createOpen = false">
            <X :size="14" />
          </button>
        </div>
        <label>
          <span>项目名称</span>
          <input
            ref="nameInput"
            v-model="name"
            type="text"
            maxlength="80"
            placeholder="例如：组会汇报"
          />
        </label>
        <label>
          <span>类型</span>
          <select v-model="template">
            <option value="slides">演示幻灯片 · 16:9</option>
            <option value="poster">学术海报 · 1:1</option>
          </select>
        </label>
        <button type="submit" class="presentation-primary" :disabled="busy || !name.trim()">
          <LoaderCircle v-if="busy" :size="14" class="spin" />
          <Presentation v-else :size="14" />
          创建并打开
        </button>
      </form>

      <p v-if="error" class="presentation-home-error" role="alert">{{ error }}</p>

      <div v-if="loading" class="presentation-home-state">
        <LoaderCircle :size="22" class="spin" />
        正在读取项目
      </div>
      <div v-else class="presentation-project-grid">
        <button
          v-for="project in projects"
          :key="project.id"
          type="button"
          class="presentation-project-card"
          :disabled="busy"
          @click="emit('open', project.id)"
        >
          <span class="presentation-project-icon">
            <Presentation :size="19" aria-hidden="true" />
          </span>
          <span class="presentation-project-body">
            <strong>{{ project.name }}</strong>
            <small>{{
              project.template === "poster"
                ? "学术海报"
                : project.template === "pptx"
                  ? "原生 PPTX"
                  : "Slidev 幻灯片"
            }}</small>
            <span>
              <Clock3 :size="11" aria-hidden="true" />
              {{ formatTime(project.updatedAt) }}
            </span>
          </span>
        </button>
      </div>
    </div>
  </div>
</template>

<style scoped>
.presentation-home {
  width: 100%;
  height: 100%;
  overflow: auto;
  background: #181818;
  color: #e5e5e5;
}

.presentation-home-inner {
  width: min(920px, calc(100% - 64px));
  margin: 0 auto;
  padding: 42px 0;
}

.presentation-home-header {
  display: flex;
  align-items: flex-end;
  justify-content: space-between;
  gap: 20px;
  padding-bottom: 22px;
  border-bottom: 1px solid #303030;
}

.presentation-home-header > div > span {
  color: #9eb2ee;
  font-size: 11px;
  font-weight: 650;
  text-transform: uppercase;
}

.presentation-home-header h1 {
  margin: 7px 0 0;
  font-size: 28px;
  font-weight: 630;
}

.presentation-home-header p {
  margin: 7px 0 0;
  color: #888;
  font-size: 12px;
}

.presentation-primary {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 6px;
  height: 34px;
  padding: 0 12px;
  border: 1px solid #526eb8;
  border-radius: 8px;
  background: #334b84;
  color: #f4f7ff;
  cursor: pointer;
  font-size: 12px;
  font-weight: 600;
}

.presentation-home-actions {
  display: flex;
  align-items: center;
  gap: 7px;
}

.presentation-secondary {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 6px;
  height: 34px;
  padding: 0 11px;
  border: 1px solid #414653;
  border-radius: 8px;
  background: #26282f;
  color: #cfd2dc;
  cursor: pointer;
  font-size: 12px;
}

.presentation-secondary:hover:not(:disabled) {
  border-color: #566392;
  color: #fff;
}

.presentation-secondary:disabled {
  opacity: 0.45;
}

.presentation-primary:disabled {
  opacity: 0.45;
}

.presentation-create-form {
  display: grid;
  grid-template-columns: minmax(180px, 1fr) minmax(180px, 1fr) auto;
  align-items: end;
  gap: 10px;
  margin-top: 18px;
  padding: 13px;
  border: 1px solid #3b4152;
  border-radius: 10px;
  background: #1e2026;
}

.presentation-create-heading {
  grid-column: 1 / -1;
  display: flex;
  align-items: center;
  justify-content: space-between;
}

.presentation-create-heading button {
  display: grid;
  width: 25px;
  height: 25px;
  padding: 0;
  place-items: center;
  border: 0;
  background: transparent;
  color: #888;
  cursor: pointer;
}

.presentation-create-form label {
  display: grid;
  gap: 5px;
  color: #999;
  font-size: 11px;
}

.presentation-create-form input,
.presentation-create-form select {
  height: 33px;
  padding: 0 9px;
  border: 1px solid #3c404b;
  border-radius: 7px;
  outline: 0;
  background: #17191e;
  color: #e2e2e2;
  font-size: 12px;
}

.presentation-home-error {
  margin: 14px 0 0;
  color: #ee9b94;
  font-size: 12px;
}

.presentation-home-state {
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 8px;
  min-height: 180px;
  color: #858585;
  font-size: 12px;
}

.presentation-project-grid {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 10px;
  margin-top: 24px;
}

.presentation-project-card {
  display: flex;
  align-items: center;
  gap: 12px;
  padding: 14px;
  border: 1px solid #30323a;
  border-radius: 10px;
  background: #1e1f24;
  color: inherit;
  cursor: pointer;
  text-align: left;
}

.presentation-project-card:hover:not(:disabled) {
  border-color: #53659c;
  background: #242730;
}

.presentation-project-icon {
  display: grid;
  width: 40px;
  height: 40px;
  flex: none;
  place-items: center;
  border: 1px solid #454f73;
  border-radius: 9px;
  background: #29324c;
  color: #aebff3;
}

.presentation-project-body {
  display: grid;
  gap: 4px;
  min-width: 0;
}

.presentation-project-body strong {
  overflow: hidden;
  font-size: 13px;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.presentation-project-body small {
  color: #858b9c;
  font-size: 10px;
}

.presentation-project-body > span {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  color: #6e7180;
  font-size: 10px;
}

.spin {
  animation: spin 0.9s linear infinite;
}

@keyframes spin {
  to {
    transform: rotate(360deg);
  }
}

@media (max-width: 800px) {
  .presentation-home-inner {
    width: calc(100% - 30px);
    padding-top: 24px;
  }

  .presentation-project-grid,
  .presentation-create-form {
    grid-template-columns: 1fr;
  }
}
</style>
