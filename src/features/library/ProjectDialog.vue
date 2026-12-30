<script setup lang="ts">
import { FolderOpen, X } from "lucide-vue-next";
import {
  draft,
  creating,
  projectError,
  chooseRoot,
  saveProject,
  saving,
} from "@/composables/useResearch";
const emit = defineEmits<{ saved: [id: string] }>();
async function save() {
  const id = await saveProject();
  if (id !== undefined) emit("saved", id);
}
</script>
<template>
  <div
    v-if="draft"
    class="veil"
    @keydown.esc.stop="draft = null"
    @click.self="draft = null"
  >
    <form
      role="dialog"
      aria-modal="true"
      aria-label="科研项目"
      @submit.prevent="save"
    >
      <header>
        {{ draft.id ? "编辑科研项目" : "添加科研项目"
        }}<button
          type="button"
          :disabled="saving"
          aria-label="关闭"
          @click="draft = null"
        >
          <X :size="18" />
        </button>
      </header>
      <div v-if="!draft.id" class="tabs">
        <button
          v-for="(title, i) in ['绑定已有文件夹', '新建文件夹']"
          :key="title"
          type="button"
          :class="{ chosen: creating === !!i }"
          @click="
            if (creating !== !!i) {
              creating = !!i;
              draft.root = '';
              projectError = '';
            }
          "
        >
          {{ title }}
        </button>
      </div>
      <label
        >{{ creating ? "父目录" : "项目文件夹"
        }}<button
          class="path"
          type="button"
          :disabled="!!draft.id"
          @click="chooseRoot"
        >
          <FolderOpen :size="17" />{{
            draft.root ||
            (creating ? "默认位置 · ~/SciBento Projects" : "选择本地文件夹")
          }}
        </button></label
      >
      <label
        >项目名称<input
          v-model.trim="draft.name"
          required
          maxlength="100"
          placeholder="为课题命名"
      /></label>
      <label
        >项目描述<textarea
          v-model.trim="draft.description"
          rows="3"
          maxlength="1500"
          placeholder="研究目标、实验条件、当前进展（可选）"
        />
      </label>
      <label v-if="draft.id" class="row"
        ><input
          v-model="draft.archived"
          type="checkbox"
        />归档项目，停止扫描并保留本地文件</label
      >
      <p>
        自动索引目录内的文件并监听变化。索引保存在本机。项目对话会向所选模型提供项目描述，并允许检索项目内的资源。
      </p>
      <p v-if="projectError" role="alert" style="color: var(--danger)">
        {{ projectError }}
      </p>
      <footer>
        <button type="button" @click="draft = null">取消</button
        ><button
          type="submit"
          class="save"
          :disabled="saving || !draft.name || (!creating && !draft.root)"
        >
          {{ saving ? "保存中…" : "保存项目" }}
        </button>
      </footer>
    </form>
  </div>
</template>
<style scoped>
.veil {
  position: fixed;
  inset: 0;
  background: #0007;
  z-index: 200;
  display: grid;
  place-items: center;
  color: var(--text);
}
form {
  background: var(--bg);
  border: 1px solid var(--app-border-strong);
  border-radius: 16px;
  box-shadow: 0 20px 70px #0004;
  padding: 24px;
  width: min(460px, 94vw);
  max-height: 92vh;
  overflow: auto;
  display: grid;
  gap: 16px;
  font-size: 14px;
}
header,
footer,
.tabs,
.path,
.row {
  display: flex;
  align-items: center;
  gap: 10px;
}
header {
  font-weight: 600;
  font-size: 18px;
  justify-content: space-between;
}
footer {
  justify-content: flex-end;
}
label {
  display: grid;
  gap: 7px;
}
button,
input:not([type="checkbox"]),
textarea,
.tabs {
  border-radius: 8px;
  background: var(--surface);
  padding: 9px 12px;
  color: inherit;
  border: 1px solid var(--app-border);
  min-width: 0;
}
button {
  cursor: pointer;
}
header button {
  background: none;
  border: 0;
  padding: 4px;
}
.tabs {
  padding: 3px;
  gap: 0;
}
.tabs button {
  flex: 1;
  border: 0;
}
.tabs .chosen {
  background: var(--bg);
  box-shadow: 0 1px 4px #0002;
}
.path {
  text-align: left;
  overflow-wrap: anywhere;
}
.save {
  background: var(--brand);
  color: white;
}
.save:disabled {
  opacity: 0.45;
}
p {
  color: var(--text-subtle);
  font-size: 12px;
  line-height: 1.7;
  margin: 0;
}
</style>
