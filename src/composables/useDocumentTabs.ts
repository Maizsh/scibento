import {
  computed,
  shallowReactive,
  watchEffect,
  type Ref,
  type ComponentPublicInstance,
} from "vue";
import { invoke } from "@tauri-apps/api/core";
import { useWorkspaceTabs, type Tab, type Kind } from "./useWorkspaceTabs";
import {
  chooseEntry,
  relative,
  discover,
  pendingEntry,
  manuscripts,
  type Manuscript,
} from "./useProjectWork";
import { assets, report, type Asset } from "./useResearch";
import type PaperWorkspace from "@/features/paper-reader/PaperWorkspace.vue";
import type LatexWorkspace from "@/features/latex/LatexWorkspace.vue";
type DocumentView =
  | InstanceType<typeof LatexWorkspace>
  | InstanceType<typeof PaperWorkspace>;
function unsaved(d?: DocumentView) {
  return !!d && "dirty" in d && d.dirty;
}
export function useDocumentTabs(scope: Ref<string>) {
  const docs = shallowReactive<Record<string, DocumentView>>({});
  const {
    tabs,
    current,
    go,
    recent,
    past,
    future,
    travel,
    close,
    others,
    pin,
    move,
    record,
  } = useWorkspaceTabs(beforeClose);
  async function beforeClose(t: Tab) {
    const d = docs[t.id];
    if (!d) return true;
    if (
      ("building" in d && (d.building || d.saving)) ||
      ("chatRunning" in d && d.chatRunning) ||
      ("editRunning" in d && d.editRunning)
    ) {
      report("请等待任务完成后再关闭");
      return false;
    }
    if ("dirty" in d && d.dirty && !(await d.saveCurrent())) return false;
    return true;
  }
  const activeModeId = computed(() => current.value.kind);
  const docTabs = computed(() =>
    tabs.value.filter(
      (t) => t.visited && ["paper", "writing"].includes(t.kind),
    ),
  );
  const dirty = computed(() =>
    docTabs.value.filter((t) => unsaved(docs[t.id])).map((t) => t.id),
  );
  const active = computed(() => docs[current.value.id]);
  const paperView = computed(() =>
    active.value && "openPdfPath" in active.value ? active.value : undefined,
  );
  const latexView = computed(() =>
    active.value && "openProject" in active.value ? active.value : undefined,
  );
  const activeFile = computed(
    () =>
      assets.value.find((a) => a.id === current.value.asset) ??
      current.value.file,
  );
  function documentRef(
    t: Tab,
    instance: ComponentPublicInstance | Element | null,
  ) {
    const d = instance as DocumentView | null;
    if (!d) {
      delete docs[t.id];
      return;
    }
    if (docs[t.id] === d) return;
    docs[t.id] = d;
    if ("openPdfPath" in d && t.path) void d.openPdfPath(t.path);
    if ("openProject" in d) {
      if (t.external)
        void d.openProject(
          t.external,
          t.chapter ||
            localStorage.getItem("desk.tex." + t.external) ||
            undefined,
        );
      else if (t.path)
        d.openProjectFolder(
          t.path.replace(/[/\\][^/\\]+$/, ""),
          t.path.split(/[/\\]/).pop(),
        );
    }
  }
  watchEffect(() => {
    for (const t of docTabs.value) {
      const d = docs[t.id];
      if (!d) continue;
      const p = "paper" in d ? d.paper : d.project;
      if (!p) continue;
      t.external = p.id;
      t.title = t.alias || ("name" in p ? p.name : p.title) || t.title;
      if ("activeFilePath" in d && d.activeFilePath)
        t.chapter = d.activeFilePath;
      if (t.kind === "paper" && t.path)
        localStorage.setItem("paper.path." + t.path, p.id);
      if ("activeFilePath" in d && d.activeFilePath)
        localStorage.setItem("desk.tex." + p.id, d.activeFilePath);
      const r = recent.value.find((r) => r.id === t.id);
      if (!r && t.id === current.value.id) record(t);
      if (r) {
        r.external = t.external;
        r.title = t.title;
        r.chapter = t.chapter;
        r.path = t.path;
      }
    }
  });
  async function openManuscript(
    p: Manuscript,
    source?: string,
    alias?: string,
  ) {
    pendingEntry.value = undefined;
    try {
      const result = await invoke<{ id: string; name: string }>(
        "open_manuscript",
        { root: p.root, entry: relative(p.root, p.path) },
      );
      const chapter = source ? relative(p.root, source) : undefined;
      const existing = tabs.value.find(
        (t) =>
          t.kind === "writing" &&
          t.external === result.id &&
          (t.project || "") === p.project,
      );
      if (existing) {
        if (chapter && !docs[existing.id]) existing.chapter = chapter;
        if (alias) existing.alias = alias;
        go(existing);
        const d = docs[existing.id];
        if (chapter && d && "openFile" in d) await d.openFile(chapter);
      } else
        go({
          id: crypto.randomUUID(),
          kind: "writing",
          project: p.project,
          path: p.path,
          title: alias || result.name,
          alias,
          external: result.id,
          chapter,
          asset: assets.value.find((a) => a.path === p.path)?.id,
        });
      if (!p.external) void discover();
      return result.id;
    } catch (e) {
      report(e);
    }
  }
  function openDocument(kind: Kind, title: string, path = "", a?: Asset) {
    if (kind === "writing" && path) {
      const owner = a?.projects.includes(scope.value)
        ? scope.value
        : a?.projects[0] ||
          manuscripts.value.find((p) => p.members.includes(path))?.project ||
          scope.value;
      const entry = chooseEntry(
        path,
        owner,
        current.value.kind === "writing" ? current.value.external : undefined,
      );
      if (entry) void openManuscript(entry, path);
      return;
    }
    const external =
      a?.external ||
      (kind === "paper" && path
        ? localStorage.getItem("paper.path." + path)
        : "") ||
      "";
    const exists = tabs.value.find(
      (t) =>
        t.kind === kind &&
        ((path && t.path === path) ||
          (external && t.external === external) ||
          (!path && !t.external && !t.path)),
    );
    go(
      exists || {
        kind,
        title,
        id: crypto.randomUUID(),
        project: a?.projects.includes(scope.value)
          ? scope.value
          : a?.projects[0] || scope.value,
        path,
        external,
        asset: a?.id,
        file:
          kind === "file" && a && !assets.value.some((r) => r.id === a.id)
            ? a
            : undefined,
      },
    );
  }
  function openExisting(t: Tab, id: string) {
    const other = tabs.value.find(
      (x) => x.kind === t.kind && x.external === id,
    );
    if (other) {
      go(other);
      return;
    }
    const d = docs[t.id];
    if ("loadFromHome" in d) d.loadFromHome(id);
  }
  function openAsset(a: Asset) {
    if (
      a.origin === "bundle" ||
      a.origin === "slides" ||
      /\.pptx?$/i.test(a.path)
    ) {
      void invoke("open_resource", { id: a.id, folder: false }).catch(report);
      return;
    }
    const kind =
      a.kind === "文献"
        ? "paper"
        : a.origin === "latex" || /\.tex$/i.test(a.path)
          ? "writing"
          : "file";
    openDocument(kind, a.name, a.path, a);
  }

  async function canCloseWindow() {
    for (const t of docTabs.value) {
      if (dirty.value.includes(t.id) && !(await beforeClose(t))) return false;
    }
    return true;
  }
  return {
    tabs,
    current,
    go,
    recent,
    past,
    future,
    travel,
    close,
    others,
    pin,
    move,
    record,
    docTabs,
    dirty,
    paperView,
    latexView,
    activeModeId,
    activeFile,
    documentRef,
    openExisting,
    openManuscript,
    openDocument,
    openAsset,
    canCloseWindow,
  };
}
