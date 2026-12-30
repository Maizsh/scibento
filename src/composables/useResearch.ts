import { computed, ref, watch } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { emit, listen } from "@tauri-apps/api/event";
import { open } from "@tauri-apps/plugin-dialog";
import {
  BookOpen,
  ChartSpline,
  CodeXml,
  File,
  FileText,
  Image,
  Presentation,
  Table2,
} from "lucide-vue-next";

export interface Project {
  id: string;
  name: string;
  root: string;
  description: string;
  archived: boolean;
}
export interface Asset {
  id: string;
  name: string;
  path: string;
  kind: string;
  modified: number;
  size: number;
  tags: string;
  favorite: boolean;
  origin: string;
  external: string;
  projects: string[];
  parents?: Record<string, string>;
  indexed: boolean;
  summary?: string;
  suggested_tags?: string;
}
export const icons: Record<string, typeof File> = {
  文献: BookOpen,
  图表: ChartSpline,
  图片: Image,
  数据: Table2,
  代码: CodeXml,
  程序项目: CodeXml,
  文稿: FileText,
  演示: Presentation,
  其他: File,
};
export const projects = ref<Project[]>([]);
export const assets = ref<Asset[]>([]);
export const activeProjects = computed(() =>
  projects.value.filter((p) => !p.archived),
);
export const notice = ref("");
export const scanning = ref(false);
export const draft = ref<Project | null>(null);
export const creating = ref(false);
export const saving = ref(false);
let sequence = 0;
let timer: number;
export function report(error: unknown) {
  notice.value = String((error as { message?: string })?.message || error);
  clearTimeout(timer);
  timer = window.setTimeout(() => (notice.value = ""), 6500);
}

// Keep the system launch action aligned with research/index.rs::can_open.
export function canLaunch(path: string) {
  return /\.(pdf|png|jpe?g|gif|webp|tiff?|xlsx|docx|pptx|csv|tsv|txt|md|tex|bib|opju)$/i.test(
    path,
  );
}
export function sizeLabel(bytes: number) {
  return bytes < 1024
    ? bytes + " B"
    : bytes < 1048576
      ? Math.ceil(bytes / 1024) + " KB"
      : (bytes / 1048576).toFixed(1) + " MB";
}
export function search(query: string, refresh = false) {
  return invoke<{ projects: Project[]; assets: Asset[] }>("research_catalog", {
    query,
    refresh,
  });
}
export function useSearch() {
  const query = ref("");
  const matches = ref<Asset[] | null>(null);
  watch([query, assets], ([q], _, cleanup) => {
    if (!q.trim()) {
      matches.value = null;
      return;
    }
    matches.value = null;
    let current = true;
    const timeout = setTimeout(() => {
      search(q)
        .then((data) => {
          if (current) matches.value = data.assets;
        })
        .catch(report);
    }, 160);
    cleanup(() => {
      current = false;
      clearTimeout(timeout);
    });
  });
  return {
    query,
    results: computed(() =>
      query.value.trim() ? (matches.value ?? []) : assets.value,
    ),
  };
}
export async function loadCatalog(refresh = false) {
  const seq = ++sequence;
  if (refresh) scanning.value = true;
  try {
    const data = await search("", refresh);
    if (seq !== sequence) return;
    projects.value = data.projects;
    assets.value = data.assets;
    void indexPapers();
  } catch (e) {
    report(e);
  } finally {
    if (refresh) scanning.value = false;
  }
}
export async function connectResearch() {
  const changed = await listen("research:changed", () => void loadCatalog());
  const error = await listen<string>("research:error", (e) =>
    report(e.payload),
  );
  await loadCatalog();
  return () => {
    changed();
    error();
  };
}
export async function chooseRoot() {
  try {
    const root = await open({ directory: true, multiple: false });
    if (root && draft.value) {
      draft.value.root = root;
      if (!creating.value && !draft.value.name)
        draft.value.name = root.split(/[\\/]/).pop() || "";
    }
  } catch (e) {
    report(e);
  }
}
export const projectError = ref("");
export function editProject(p?: Project, create = !p) {
  projectError.value = "";
  creating.value = create;
  draft.value = p
    ? { ...p }
    : { id: "", root: "", name: "", description: "", archived: false };
}
export async function saveProject() {
  if (!draft.value || saving.value) return;
  projectError.value = "";
  saving.value = true;
  try {
    const project = draft.value;
    const id = await invoke<string>("save_research_project", {
      project,
      create: creating.value,
    });
    draft.value = null;
    await loadCatalog();
    await emit("research:rescan").catch(report);
    return project.archived ? "" : id;
  } catch (e) {
    projectError.value = String(e);
  } finally {
    saving.value = false;
  }
}
export async function updateAsset(
  a: Asset,
  tags = a.tags,
  favorite = a.favorite,
  links = a.projects,
) {
  try {
    await invoke("update_resource", { id: a.id, tags, favorite, links });
    await loadCatalog();
  } catch (e) {
    report(e);
  }
}
export function readBytes(a: Asset) {
  return invoke<ArrayBuffer>("resource_bytes", { id: a.id });
}
let indexing = false;
const attempted = new Set<string>();
async function indexPapers() {
  if (indexing) return;
  indexing = true;
  try {
    while (true) {
      const a = assets.value.find(
        (x) =>
          x.kind === "文献" &&
          !x.indexed &&
          x.size <= 32 * 1024 * 1024 &&
          !attempted.has(x.id + x.modified),
      );
      if (!a) break;
      attempted.add(a.id + a.modified);
      try {
        const { loadPdfDocument } = await import(
          "@/features/paper-reader/pdfExtraction"
        );
        const task = loadPdfDocument(new Uint8Array(await readBytes(a)));
        try {
          const pdf = await task.promise;
          let text = "";
          for (let i = 1; i <= pdf.numPages && text.length < 500000; i++) {
            const page = await pdf.getPage(i);
            const content = await page.getTextContent();
            text +=
              "\n[p." +
              i +
              "] " +
              content.items
                .map((item) => ("str" in item ? item.str : ""))
                .join(" ");
            page.cleanup();
          }
          await invoke("index_pdf_text", {
            id: a.id,
            modified: a.modified,
            text: text.slice(0, 500000),
          });
          a.indexed = true;
        } finally {
          await task.destroy();
        }
      } catch {
        /* Locked or malformed PDFs remain available by file name. */
      }
      await new Promise((resolve) => setTimeout(resolve, 120));
    }
  } finally {
    indexing = false;
  }
}
