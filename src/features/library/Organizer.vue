<script setup lang="ts">
import { ref, watch } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { refreshHistory } from "../artifacts/history";
import { X, Sparkles } from "lucide-vue-next";
import { activeProjects, icons, loadCatalog } from "@/composables/useResearch";
const props = defineProps<{ scope: string; initial?: string }>();
const emit = defineEmits<{ close: [] }>();
type Rules = {
  mode: string;
  instruction: string;
  exclude: string;
  disabled: string[];
};
type Suggestion = {
  rel: string;
  action: string;
  reason: string;
  title: string;
  tags: string;
  target: string;
};
type Review = {
  token: string;
  mode: string;
  count: number;
  remaining: number;
  suggestions: Suggestion[];
};
type Status = {
  total: number;
  policy: { choices: Record<string, string>; rules: Rules | null };
  defaults: Rules;
  review: Review | null;
  history: { time: number; label: string }[];
};
const names: Record<string, string> = {
  include: "收录",
  exclude: "移出",
  describe: "完善信息",
  duplicate: "标记重复",
  version: "标记版本",
  link: "关联",
  group: "聚合",
  ignore: "忽略",
};
const project = ref(props.scope || activeProjects.value[0]?.id || "");
const tab = ref(project.value ? "整理建议" : "收录规则"),
  mode = ref(props.initial !== undefined ? "smart" : "quick"),
  instruction = ref(""),
  busy = ref(false),
  error = ref(""),
  selected = ref<number[]>([]),
  full = ref(false);
const data = ref<Status>(),
  rules = ref<Rules>(),
  review = ref<Review | null>();
const cmd = <T,>(action: string, payload: object = {}) =>
  invoke<T>("organize_project", { action, project: project.value, payload });
async function run(action: string, payload: object = {}) {
  if (busy.value) return;
  busy.value = true;
  error.value = "";
  try {
    if (action === "analyze") {
      review.value = await cmd<Review>("analyze", {
        mode: mode.value,
        instruction: instruction.value,
        full: full.value,
      });
      instruction.value = "";
      full.value = false;
    } else {
      if (action !== "status") {
        await cmd(action, payload);
        await loadCatalog();
        if (action === "undo") await refreshHistory();
      }
      data.value = await cmd<Status>("status");
      rules.value = data.value.policy.rules || data.value.defaults;
      review.value = data.value.review;
    }
    selected.value = [];
  } catch (e) {
    error.value = String(e);
  } finally {
    busy.value = false;
  }
}
watch(
  project,
  (_, previous) => {
    data.value = undefined;
    review.value = null;
    instruction.value = previous === undefined ? props.initial || "" : "";
    if (!project.value) tab.value = "收录规则";
    void run("status");
  },
  { immediate: true },
);
</script>
<template>
  <Teleport to="body"
    ><div
      class="organizer"
      @click.self="emit('close')"
      @keydown.esc.stop="emit('close')"
    >
      <section role="dialog" aria-label="资源整理" aria-modal="true">
        <header>
          <Sparkles :size="18" /><strong>资源整理</strong>
          <select v-model="project" :disabled="busy" aria-label="整理项目">
            <option value="">全局默认规则</option>
            <option v-for="p in activeProjects" :key="p.id" :value="p.id">
              {{ p.name }}
            </option>
          </select>
          <button @click="emit('close')" aria-label="关闭">
            <X :size="16" />
          </button>
        </header>
        <nav>
          <button
            v-for="t in project
              ? ['整理建议', '收录规则', '历史']
              : ['收录规则', '历史']"
            :key="t"
            :class="{ on: tab === t }"
            @click="tab = t"
          >
            {{ t }}
          </button>
        </nav>
        <p v-if="error" role="alert">{{ error }}</p>
        <main v-if="data">
          <template v-if="tab === '整理建议'">
            <template v-if="!review">
              <div class="line">
                <b>{{ data.total }} 个项目文件</b
                ><select v-model="mode" :disabled="busy" aria-label="整理模式">
                  <option value="quick">快速 · 本地规则</option>
                  <option value="smart">智能 · Agent</option>
                  <option value="deep">深度 · Agent + 摘录</option>
                </select>
              </div>
              <p>
                {{
                  mode === "quick"
                    ? "本地检查重复内容、疑似版本和引用关系。每批最多 500 个候选，哈希检查限单文件 16 MB、合计 128 MB。"
                    : "将最多 60 个候选的相对路径、类型、大小、摘要和整理要求发送至当前模型。"
                }}{{
                  mode === "deep"
                    ? "另附前 20 项中的文本开头，每项最多 700 字节。"
                    : ""
                }}
              </p>
              <textarea
                v-if="mode !== 'quick'"
                v-model="instruction"
                placeholder="例如，收录实验脚本，为结果数据拟中文名称，标记可能的版本"
                maxlength="1500"
              />
              <label
                ><input
                  type="checkbox"
                  v-model="full"
                />重新分析已检查的文件</label
              >
              <p>
                默认只分析新增或变更的候选。有具体要求时会重新分析。所有建议均需确认，原件不会移动或删除。
              </p>
              <button class="primary" :disabled="busy" @click="run('analyze')">
                {{ busy ? "正在分析…" : "生成整理建议" }}
              </button>
            </template>
            <template v-else>
              <div class="line">
                <b
                  >已检查 {{ review.count }} 项 ·
                  {{ review.suggestions.length }} 条建议</b
                ><button :disabled="busy" @click="run('dismiss')">
                  结束本批
                </button>
              </div>
              <p>
                仅应用勾选的建议，其他建议随本批结束。{{
                  review.remaining
                    ? "还有 " + review.remaining + " 项，可结束本批后继续分析。"
                    : ""
                }}
              </p>
              <label
                class="suggestion"
                v-for="(s, i) in review.suggestions"
                :key="i"
                ><input type="checkbox" v-model="selected" :value="i" /><span
                  ><b>{{ names[s.action] }} · {{ s.rel }}</b
                  >{{ s.target ? " → " + s.target : ""
                  }}<small>{{ s.title }} {{ s.tags }}</small
                  ><small>{{ s.reason }}</small></span
                ></label
              >
              <p v-if="!review.suggestions.length">本批没有待确认建议。</p>
              <footer v-else>
                <button
                  @click="
                    selected =
                      selected.length === review.suggestions.length
                        ? []
                        : review.suggestions.map((_, i) => i)
                  "
                >
                  全选 / 清空</button
                ><button
                  class="primary"
                  :disabled="busy || !selected.length"
                  @click="run('apply', { token: review.token, selected })"
                >
                  应用 {{ selected.length }} 条建议
                </button>
              </footer>
            </template>
          </template>
          <template v-if="tab === '收录规则' && rules">
            <p>
              {{
                project
                  ? data.policy.rules
                    ? "此项目使用独立规则"
                    : "此项目沿用全局规则"
                  : "适用于所有未单独设置的项目"
              }}。修改规则将清空对应的待审建议。
            </p>
            <select v-model="rules.mode">
              <option value="">自动精选</option>
              <option value="manual">仅手动收录</option>
              <option value="all">全部文件</option>
            </select>
            <p>不自动收录的类型</p>
            <div class="types">
              <label v-for="(_, k) in icons" :key="k"
                ><input type="checkbox" v-model="rules.disabled" :value="k" />{{
                  k
                }}</label
              >
            </div>
            <p>忽略路径 · 每行一条，支持 .gitignore 语法</p>
            <textarea v-model="rules.exclude" placeholder="cache/&#10;*.log" />
            <p>Agent 整理偏好</p>
            <textarea
              v-model="rules.instruction"
              placeholder="例如，重点保留可复现实验脚本和论文配图"
            />
            <div class="line">
              <button
                class="primary"
                :disabled="busy"
                @click="run('rules', { rules })"
              >
                保存并重新扫描</button
              ><button
                v-if="project && data.policy.rules"
                :disabled="busy"
                @click="run('rules', { rules: null })"
              >
                沿用全局规则
              </button>
            </div>
            <p v-if="Object.keys(data.policy.choices).length">手动设置</p>
            <div
              v-for="(op, path) in data.policy.choices"
              :key="path"
              class="line"
            >
              {{ names[op] }} · {{ path
              }}<button :disabled="busy" @click="run('restore', { rel: path })">
                恢复默认
              </button>
            </div>
          </template>
          <template v-if="tab === '历史'">
            <p>按最近操作依次撤销，显示最近 20 次。撤销会清空待审建议。</p>
            <div class="line" v-for="(h, i) in data.history" :key="i">
              <span
                >{{ h.label
                }}<small>{{
                  new Date(h.time * 1000).toLocaleString()
                }}</small></span
              ><button v-if="i === 0" :disabled="busy" @click="run('undo')">
                撤销
              </button>
            </div>
            <p v-if="!data.history.length">暂无可撤销的操作</p>
          </template>
        </main>
      </section>
    </div></Teleport
  >
</template>
<style scoped>
.organizer {
  position: fixed;
  inset: 0;
  display: grid;
  place-items: center;
  background: #0006;
  z-index: 1200;
  color: var(--text);
  font-size: 13px;
}
section {
  width: min(600px, 92vw);
  max-height: 85vh;
  display: flex;
  flex-direction: column;
  background: var(--bg);
  border: 1px solid var(--app-border);
  border-radius: 16px;
  padding: 22px;
  box-shadow: 0 25px 65px #0003;
}
header,
nav,
.line,
.types,
label,
footer,
button {
  display: flex;
  align-items: center;
  gap: 10px;
}
strong {
  font-size: 17px;
  flex: 1;
}
nav,
.line,
footer {
  padding: 12px 0;
}
nav,
.suggestion {
  border-bottom: 1px solid var(--app-border);
}
.line,
footer {
  justify-content: space-between;
  overflow-wrap: anywhere;
}
.types {
  flex-wrap: wrap;
}
main {
  overflow: auto;
  min-height: 0;
}
select,
button,
textarea {
  font: inherit;
  color: inherit;
  background: var(--surface);
  border: 1px solid var(--app-border);
  padding: 8px 12px;
  border-radius: 8px;
  max-width: 100%;
}
select {
  max-width: 60%;
}
button,
label {
  cursor: pointer;
  flex-shrink: 0;
}
button:hover,
.on {
  color: var(--focus);
  background: var(--surface-hover);
}
.primary {
  background: var(--brand);
  color: white;
}
button:disabled {
  opacity: 0.55;
}
textarea {
  width: 100%;
  resize: vertical;
  min-height: 68px;
  margin-bottom: 10px;
  box-sizing: border-box;
}
p,
small {
  display: block;
  color: var(--text-subtle);
  line-height: 1.65;
  margin: 10px 0;
}
.suggestion {
  padding: 12px 0;
  align-items: flex-start;
  overflow-wrap: anywhere;
}
small {
  margin: 3px 0 0;
  font-size: 12px;
}
footer {
  position: sticky;
  bottom: 0;
  background: var(--bg);
}
[role="alert"] {
  color: var(--warning);
}
</style>
