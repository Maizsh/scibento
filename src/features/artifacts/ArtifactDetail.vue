<script setup lang="ts">
import { computed, ref, watch } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { save } from "@tauri-apps/plugin-dialog";
import { X } from "lucide-vue-next";
import { assets, report, sizeLabel } from "@/composables/useResearch";
import {
  history,
  taskStatus,
  detail,
  selected,
  cover,
  refreshHistory,
  label,
  state,
  type Version,
} from "./history";
import ResourcePreview from "../library/ResourcePreview.vue";
const emit = defineEmits<{
  use: [v: Version, edit: boolean];
  chat: [id: string];
}>();
const v = computed(() => selected(detail.value));
const run = computed(() =>
  history.value.runs.find((r) => r.id === v.value?.run),
);
const path = ref("");
const expanded = ref(false);
watch(detail, () => {
  path.value = "";
  expanded.value = false;
});
const primary = computed(
  () =>
    v.value?.files.filter(
      (f) =>
        ["output", "scripts", "inputs"].includes(f.role) ||
        f.changed ||
        !f.saved,
    ) ?? [],
);
const materials = computed(() => {
  const all = v.value?.files ?? [];
  return expanded.value || all.length <= 5 || !primary.value.length
    ? all
    : primary.value;
});
const file = computed(
  () =>
    v.value?.files.find((f) => f.path === path.value) ||
    (v.value && cover(v.value)),
);
async function archive(item: Version) {
  try {
    await invoke("archive_artifact", {
      id: item.artifact,
      archive: !item.archived,
    });
    detail.value = "";
    await refreshHistory();
  } catch (e) {
    report(e);
  }
}
async function download(item: Version) {
  try {
    const dest = await save({
      defaultPath:
        "SciBento-" + item.artifact.slice(0, 8) + "-v" + item.version + ".zip",
      filters: [{ name: "材料包", extensions: ["zip"] }],
    });
    if (!dest) return;
    await invoke("export_artifact", { id: item.id, path: dest });
    report("材料包已保存");
  } catch (e) {
    report(e);
  }
}
</script>
<template>
  <div v-if="v && file" class="veil" @click.self="detail = ''">
    <section role="dialog" aria-modal="true" aria-label="科研成果详情">
      <header>
        <strong>{{ v.title }}</strong>
        <select v-model="detail" aria-label="历史版本">
          <option
            v-for="x in history.versions.filter(
              (x) => x.artifact === v?.artifact,
            )"
            :value="x.id"
            :key="x.id"
          >
            v{{ x.version }} · {{ new Date(x.started * 1000).toLocaleString() }}
          </option>
        </select>
        <button aria-label="关闭" @click="detail = ''"><X :size="17" /></button>
      </header>
      <main>
        <div class="left">
          <ResourcePreview
            :version="v.id"
            :asset="{
              ...file,
              id: v.id,
              modified: v.started,
              kind: v.kind === '图像' ? '图片' : v.kind,
            }"
            detail
          />
          <p>{{ file.path }} · {{ sizeLabel(file.size) }}</p>
          <p v-if="file.source">
            原始资源 ·
            {{ assets.find((a) => a.id === file?.source)?.path || file.source }}
          </p>
          <code>SHA-256 {{ file.hash }}</code>
          <p v-if="v.details?.description">{{ v.details.description }}</p>
          <pre v-if="v.details?.parameters">{{
            JSON.stringify(v.details.parameters, null, 2)
          }}</pre>
          <h3>原始任务</h3>
          <p>{{ run?.prompt }}</p>
          <code v-for="(s, i) in run?.steps" :key="i"
            >{{ s.command || s.tool || s.type }} ·
            {{ taskStatus(s.status) }}</code
          >
        </div>
        <aside>
          <h3>{{ state(v) }}</h3>
          <p>同轮文件只表示一起生成。声明的依赖尚未经过复现验证。</p>
          <button
            v-for="f in materials"
            :key="f.path"
            :class="{ active: file.path === f.path }"
            @click="path = f.path"
          >
            <small
              >{{ label[f.role] }} {{ f.changed ? " · 来源变化" : "" }}
              {{ f.saved ? "" : " · 未快照" }}</small
            ><span :title="f.path">{{
              f.path.replace(/^(reuse-[a-f0-9]{32}\/)+/, "")
            }}</span>
          </button>
          <button
            v-if="materials.length < v.files.length"
            @click="expanded = true"
          >
            展开其余 {{ v.files.length - materials.length }} 个关联文件
          </button>
          <button v-if="v.parent" @click="detail = v.parent">
            查看上一版来源
          </button>
        </aside>
      </main>
      <footer>
        <button @click="emit('chat', v.workspace)">查看会话</button
        ><button @click="archive(v)">{{ v.archived ? "恢复" : "归档" }}</button
        ><button @click="download(v)">导出材料包</button
        ><button @click="emit('use', v, false)">引用完整成果</button
        ><button class="primary" @click="emit('use', v, true)">
          交给 Agent 修改
        </button>
      </footer>
    </section>
  </div>
</template>
<style scoped>
.veil {
  position: absolute;
  inset: 0;
  display: grid;
  place-items: center;
  background: #0007;
  z-index: 1;
  color: var(--text);
  font-size: 13px;
}
section {
  background: var(--bg);
  width: 100%;
  height: 100%;
  max-height: 100%;
  display: grid;
  grid-template-rows: auto minmax(0, 1fr) auto;
  border: 1px solid var(--app-border);
  border-radius: 0;
  overflow: hidden;
}
header,
footer {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 15px 20px;
  flex-wrap: wrap;
}
header {
  border-bottom: 1px solid var(--app-border);
}
strong {
  flex: 1;
  font-size: 17px;
  overflow-wrap: anywhere;
}
main {
  display: grid;
  grid-template-columns: minmax(0, 1fr) min(36%, 280px);
  overflow: auto;
}
.left,
aside {
  padding: 20px;
  overflow-wrap: anywhere;
}
aside {
  border-left: 1px solid var(--app-border);
}
.preview {
  height: 34vh;
}
.left :deep(pre) {
  max-height: 34vh;
}
button,
select {
  background: var(--surface);
  border-radius: 8px;
  border: none;
  cursor: pointer;
  color: inherit;
  padding: 9px 12px;
}
aside button {
  display: grid;
  width: 100%;
  margin-bottom: 7px;
  text-align: left;
  gap: 4px;
}
.active,
button:hover {
  background: var(--surface-hover);
  color: var(--focus);
}
code,
small,
p,
pre {
  display: block;
  color: var(--text-muted);
  font-size: 12px;
  white-space: pre-wrap;
  user-select: text;
  margin: 8px 0;
}
small {
  margin: 0;
  color: var(--focus);
}
footer {
  justify-content: flex-end;
  border-top: 1px solid var(--app-border);
}
.primary {
  background: var(--brand);
  color: white;
}
.veil {
  container-type: inline-size;
}
@container (max-width: 560px) {
  main {
    grid-template-columns: minmax(0, 1fr);
  }
  main > * {
    overflow: visible;
  }
  header,
  footer {
    padding: 10px;
    gap: 5px;
  }
}
</style>
