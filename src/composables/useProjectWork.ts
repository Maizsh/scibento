import { computed, ref, watch } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { assets, projects, report, type Asset } from "./useResearch";
import { stored } from "./useWorkspaceTabs";

export interface Manuscript {
  project: string;
  root: string;
  path: string;
  title: string;
  external: string | null;
  members: string[];
}
export interface WorkItem {
  key: string;
  project: string;
  name: string;
  path: string;
  kind: string;
  paper?: Manuscript;
  asset?: Asset;
}
interface Pref {
  name?: string;
  hidden?: boolean;
  pinned?: boolean;
  last?: number;
  rank?: number;
}
const prefs = stored<Record<string, Pref>>("shortcuts", {});
export const manuscripts = ref<Manuscript[]>([]);
let seq = 0;
export async function discover() {
  if (!("__TAURI_INTERNALS__" in window)) return;
  const generation = ++seq;
  try {
    const list = await invoke<Manuscript[]>("manuscript_catalog");
    if (generation === seq) manuscripts.value = list;
  } catch (e) {
    report(e);
  }
}
watch(projects, () => void discover());
export function preference(w: WorkItem) {
  return prefs.value[w.key] ?? {};
}
export function change(w: WorkItem, patch: Pref) {
  prefs.value[w.key] = { ...preference(w), ...patch };
}
export const work = computed(() => {
  const list: WorkItem[] = manuscripts.value.map((p) => ({
    project: p.project,
    key: JSON.stringify([p.project, p.path]),
    path: p.path,
    kind: "论文",
    name: p.title,
    paper: p,
  }));
  const paths = new Set(list.map((w) => w.path));
  for (const a of assets.value) {
    if (
      (!["文献", "图表", "数据", "程序项目"].includes(a.kind) &&
        a.origin !== "bundle" &&
        !/\.pptx$/i.test(a.path)) ||
      paths.has(a.path)
    )
      continue;
    for (const project of a.projects) {
      if (a.parents?.[project]) continue;
      list.push({
        key: JSON.stringify([project, a.path]),
        name: a.name,
        kind: a.origin === "bundle" ? "程序" : a.kind,
        project,
        path: a.path,
        asset: a,
      });
    }
  }
  for (const w of list) w.name = preference(w).name || w.name;
  return list;
});
export function forProject(id: string, all = false) {
  const weight = (w: WorkItem) =>
    w.paper ? 0 : w.kind === "程序" ? 1 : w.kind === "图表" ? 2 : 3;
  return work.value
    .filter((w) => w.project === id && (all || !preference(w).hidden))
    .sort((a, b) => {
      const x = preference(a),
        y = preference(b);
      return (
        Number(!!y.pinned) - Number(!!x.pinned) ||
        (x.rank ?? Infinity) - (y.rank ?? Infinity) ||
        (y.last || 0) - (x.last || 0) ||
        weight(a) - weight(b)
      );
    });
}
export function reorder(from: string, to: WorkItem) {
  const items = forProject(to.project);
  const start = items.findIndex((w) => w.key === from),
    end = items.findIndex((w) => w.key === to.key);
  if (start < 0 || end < 0 || start === end) return;
  const [item] = items.splice(start, 1);
  items.splice(end, 0, item);
  change(item, { pinned: !!preference(to).pinned });
  items.forEach((it, rank) => change(it, { rank }));
}
export const pendingEntry = ref<{
  path: string;
  papers: Manuscript[];
  project: string;
}>();
export const norm = (path: string) => path.split("\\").join("/");
export function relative(root: string, path: string) {
  return norm(path).slice(norm(root).length + 1);
}
export function directEntry(path: string, project: string): Manuscript {
  return {
    root: path.replace(/[/\\][^/\\]+$/, ""),
    path,
    project,
    title: path
      .split(/[/\\]/)
      .pop()!
      .replace(/\.tex$/i, ""),
    members: [path],
    external: null,
  };
}
export function chooseEntry(path: string, project: string, currentId?: string) {
  const candidates = manuscripts.value.filter(
    (p) =>
      (!project || project === p.project) &&
      p.members.some((m) => norm(m) === norm(path)),
  );
  const exact = candidates.find((p) => norm(p.path) === norm(path));
  const preferred = candidates.find(
    (p) => currentId && p.external === currentId,
  );
  if (exact || preferred || candidates.length === 1)
    return exact ?? preferred ?? candidates[0];
  if (!candidates.length) {
    const folders = manuscripts.value.filter(
      (p) =>
        (!project || p.project === project) &&
        norm(path).startsWith(norm(p.root) + "/"),
    );
    if (!folders.length) return directEntry(path, project);
    candidates.push(...folders);
  }
  pendingEntry.value = { path, project, papers: candidates };
}
