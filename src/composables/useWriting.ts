import { computed, ref } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { stored } from "./useWorkspaceTabs";
import { report, assets, type Asset } from "./useResearch";
import {
  manuscripts,
  norm,
  preference,
  type Manuscript,
} from "./useProjectWork";
import type { LatexProjectSummary } from "@/features/latex/types";

interface Registered extends LatexProjectSummary {
  available: boolean;
  preview: boolean;
  mainFile: string;
}
export interface Paper extends Manuscript {
  relocatable: boolean;
  available: boolean;
  preview: boolean;
  last: number;
  template: string;
  star: boolean;
  chapter: string;
}
const entries = ref<Registered[]>([]);
const prefs = stored<
  Record<
    string,
    { name?: string; star?: boolean; last?: number; chapter?: string }
  >
>("writing.preferences", {});
export function updatePaper(
  path: string,
  patch: { name?: string; star?: boolean; last?: number; chapter?: string },
) {
  const key = norm(path);
  prefs.value[key] = { ...prefs.value[key], ...patch };
}
let turn = 0;
export async function refreshPapers() {
  if (!("__TAURI_INTERNALS__" in window)) return;
  const request = ++turn;
  try {
    const rows = await invoke<Registered[]>("writing_catalog");
    if (request === turn) entries.value = rows;
  } catch (e) {
    report(e);
  }
}
export const papers = computed(() => {
  const rows = new Map<string, Paper>();
  const add = (m: Manuscript, r?: Registered) => {
    const key = norm(m.path),
      prev = rows.get(key);
    if (prev && !r) return;
    const w = {
      project: m.project,
      key: JSON.stringify([m.project, m.path]),
      name: m.title,
      path: m.path,
      kind: "论文",
    };
    const old = preference(w),
      pref = prefs.value[key];
    const id = r?.id || m.external;
    rows.set(key, {
      ...m,
      external: id,
      title: pref?.name || old.name || r?.name || m.title,
      star: pref?.star ?? !!old.pinned,
      available: r?.available ?? true,
      relocatable: !!r?.isExternal && !r.available,
      preview: !!r?.preview,
      template: r?.template || "folder",
      last: Math.max(pref?.last || 0, old.last || 0, r?.updatedAt || 0),
      chapter:
        pref?.chapter || (id && localStorage.getItem("desk.tex." + id)) || "",
    });
  };
  for (const m of manuscripts.value) add(m);
  for (const r of [...entries.value].reverse()) {
    const path = norm(r.rootPath) + "/" + norm(r.mainFile);
    const prev = rows.get(path);
    const owner =
      prev?.project ||
      assets.value.find((a) => norm(a.path) === path)?.projects[0] ||
      "";
    add(
      {
        root: r.rootPath,
        path,
        project: owner,
        title: r.name,
        members: prev?.members || [path],
        external: r.id,
      },
      r,
    );
  }
  return [...rows.values()].sort(
    (a, b) => b.last - a.last || a.title.localeCompare(b.title, "zh"),
  );
});
export const templates: Record<string, string> = {
  zh_article: "中文期刊",
  en_article: "英文期刊",
  thesis: "学位论文",
  folder: "LaTeX",
};
export const destination = ref<Asset>();
export const insertion = ref<{ id: string; asset: Asset }>();
