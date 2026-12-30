import { computed, ref, watch } from "vue";
import {
  Home,
  Bot,
  Library,
  BookOpen,
  Presentation,
  FileText,
  File,
  Layers3,
  Star,
  Folder,
} from "lucide-vue-next";
export const glyph = {
  home: Home,
  codex: Bot,
  library: Library,
  paper: BookOpen,
  slides: Presentation,
  writing: FileText,
  file: File,
  artifact: Layers3,
};
export type Kind = keyof typeof glyph;
export interface Tab {
  id: string;
  kind: Kind;
  title: string;
  project?: string;
  view?: string;
  path?: string;
  external?: string;
  program?: string;
  chapter?: string;
  alias?: string;
  asset?: string;
  file?: import("./useResearch").Asset;
  pinned?: boolean;
  visited?: boolean;
  time?: number;
}
export const home: Tab = {
  id: "home",
  kind: "home",
  title: "我的论文",
  pinned: true,
};
export const globalViews = [
  home,
  library("文献库"),
  library("素材库"),
] as Tab[];
export function library(view = "资源库", project = "", name = ""): Tab {
  const section = ["科研成果", "任务记录"].includes(view) ? "资源库" : view;
  return {
    kind: "library",
    id: project ? "lib/" + project : "lib//" + section,
    title: project ? name || "科研项目" : section,
    project,
    view,
  };
}
export function icon(t: Tab) {
  return t.view === "文献库"
    ? BookOpen
    : t.view === "收藏"
      ? Star
      : t.kind === "library" && t.project
        ? Folder
        : glyph[t.kind];
}
export const actions = [
  "新建 Agent 会话",
  "新建科研项目",
  "导入 PDF",
  "添加资源",
  "新建论文",
  "打开论文",
  "打开文件",
  "打开项目文件夹",
];
export function stored<T>(key: string, fallback: T) {
  let value = fallback;
  try {
    value =
      JSON.parse(localStorage.getItem("desk." + key) ?? "null") ?? fallback;
  } catch {}
  const data = ref(value) as import("vue").Ref<T>;
  watch(data, (v) => localStorage.setItem("desk." + key, JSON.stringify(v)), {
    deep: true,
  });
  return data;
}
export function useWorkspaceTabs(beforeClose: (t: Tab) => Promise<boolean>) {
  const tabs = stored<Tab[]>("tabs", [home]);
  // Earlier versions saved a separate tab for every project section.
  function migrate(items: Tab[]) {
    const result = new Map<string, Tab>();
    for (const t of items) {
      if (!(t.kind in glyph) || t.kind === "slides") continue;
      const entry = { ...t, visited: false };
      if (t.kind === "library") {
        const view = t.view === "论文与文稿" ? "资源" : t.view;
        const suffix = " · " + t.view;
        const name = t.title.endsWith(suffix)
          ? t.title.slice(0, -suffix.length)
          : t.title;
        Object.assign(entry, library(view, t.project, name));
      }
      // Recent Agent conversations share one tab but have separate session IDs.
      const key =
        entry.kind === "codex" && entry.external
          ? "session/" + entry.external
          : entry.kind === "writing" && entry.external
            ? JSON.stringify(["writing", entry.project || "", entry.external])
            : entry.id;
      const prior = result.get(key);
      if (!prior) result.set(key, entry);
      else if (entry.pinned) prior.pinned = true;
    }
    return Array.from(result.values());
  }
  tabs.value = [
    home,
    ...migrate(
      tabs.value.filter((t) => t.id !== home.id && t.kind !== "codex"),
    ),
  ];
  const recent = stored<Tab[]>("recent", []);
  recent.value = migrate(recent.value);
  const id = ref(home.id),
    past = ref<string[]>([]),
    future = ref<string[]>([]);
  const current = computed(
    () => tabs.value.find((t) => t.id === id.value) ?? home,
  );
  function record(t: Tab) {
    if (t.kind === "codex" && !t.external) return;
    if (["writing", "slides"].includes(t.kind) && !t.path && !t.external)
      return;
    if (t.kind === "home" || (t.kind === "library" && !t.project)) return;
    recent.value = [
      { ...t, time: Date.now() },
      ...recent.value.filter((x) =>
        t.kind === "library"
          ? x.kind !== "library" || x.project !== t.project
          : t.kind === "codex"
            ? x.external !== t.external
            : x.id !== t.id &&
              !(x.kind === t.kind && t.external && x.external === t.external),
      ),
    ].slice(0, 24);
  }
  function go(t: Tab, track = true) {
    let target = tabs.value.find((x) => x.id === t.id);
    if (!target) {
      tabs.value.push({ ...t, pinned: false });
      target = tabs.value[tabs.value.length - 1];
    }
    if (t.kind === "library") {
      target.view = t.view;
      target.title = t.title;
    }
    if (track && target.id !== id.value) {
      past.value.push(id.value);
      future.value = [];
    }
    target.visited = true;
    id.value = target.id;
    record(target);
  }
  function travel(back = true) {
    const key = (back ? past : future).value.pop(),
      target = tabs.value.find((t) => t.id === key);
    if (target) {
      (back ? future : past).value.push(id.value);
      go(target, false);
    }
  }
  async function close(t: Tab) {
    if (t.pinned || !(await beforeClose(t))) return;
    const i = tabs.value.findIndex((x) => x.id === t.id);
    if (i < 0) return;
    if (t.id === id.value) {
      const previous = past.value.pop();
      go(
        tabs.value.find((tab) => tab.id === previous) ??
          tabs.value[Math.max(0, i - 1)],
        false,
      );
    }
    tabs.value.splice(i, 1);
    for (const stack of [past, future])
      stack.value = stack.value.filter((k) => k !== t.id);
  }
  async function others(t: Tab) {
    go(t);
    for (const x of [...tabs.value]) if (t.id !== x.id) await close(x);
  }
  function pin(t: Tab) {
    if (t.id === home.id) return;
    t.pinned = !t.pinned;
    tabs.value.sort((a, b) => Number(!!b.pinned) - Number(!!a.pinned));
  }
  function move(key: string, to: Tab) {
    const from = tabs.value.findIndex((x) => x.id === key),
      i = tabs.value.indexOf(to);
    if (from < 1 || i < 1 || !!tabs.value[from].pinned !== !!to.pinned) return;
    const sorted = [...tabs.value];
    sorted.splice(i, 0, sorted.splice(from, 1)[0]);
    tabs.value = sorted;
  }
  return {
    tabs,
    current,
    recent,
    go,
    past,
    future,
    travel,
    close,
    others,
    pin,
    move,
    record,
  };
}
