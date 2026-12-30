import { ref } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { report } from "@/composables/useResearch";
export interface Material {
  path: string;
  role: string;
  source: string | null;
  size: number;
  hash: string;
  changed: boolean;
  saved: boolean;
}
export interface Version {
  output_root?: string;
  id: string;
  artifact: string;
  version: number;
  title: string;
  kind: string;
  files: Material[];
  workspace: string;
  run: string;
  started: number;
  project: string;
  archived: boolean;
  parent: string | null;
  details: { description?: string; parameters?: unknown } | null;
}
interface Run {
  id: string;
  workspace: string;
  project: string;
  prompt: string;
  status: string;
  started: number;
  finished: number | null;
  message: string;
  steps: {
    command?: string;
    tool?: string;
    type: string;
    status: string;
    exit?: number;
  }[];
  files: Material[];
}
export const history = ref<{ versions: Version[]; runs: Run[] }>({
  versions: [],
  runs: [],
});
export const detail = ref("");
export const selected = (id: string) =>
  history.value.versions.find((v) => v.id === id);
let seq = 0;
export async function refreshHistory() {
  const n = ++seq;
  try {
    const h = await invoke<typeof history.value>("artifact_history");
    if (n === seq) history.value = h;
  } catch (e) {
    report(e);
  }
}
export const label: Record<string, string> = {
  prior: "上版关联 · 未验证",
  excerpt: "MCP 读取摘录",
  input: "本轮引用",
  scripts: "声明脚本",
  inputs: "声明输入",
  output: "生成文件",
  related: "同轮相关",
  deleted: "已移除",
};
export function cover(v: Version) {
  return (
    v.files.find(
      (f) => f.role === "output" && /\.(png|jpg|jpeg|webp|svg)$/i.test(f.path),
    ) || v.files[0]
  );
}
export function state(v: Version) {
  return v.files.some((f) => f.changed)
    ? "来源已变化或不可用"
    : v.files.some((f) => !f.saved)
      ? "依赖外部原件"
      : v.details
        ? "Agent 声明 · 未验证"
        : "按任务关联";
}
export function latest(list: Version[]) {
  const seen = new Set<string>();
  return list.filter((v) => !seen.has(v.artifact) && seen.add(v.artifact));
}

const taskStates = new Map([
  ["completed", "已完成"],
  ["success", "已完成"],
  ["running", "进行中"],
  ["interrupted", "已停止"],
  ["cancelled", "已取消"],
  ["failed", "失败"],
  ["error", "出错"],
]);
export function taskStatus(status: string) {
  return taskStates.get(status) ?? status;
}
