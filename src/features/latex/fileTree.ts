import type { LatexFileNode } from "./types";

export type LatexTreeSort = "folders" | "name";

const TEXT_EXTENSIONS = new Set([
  "tex",
  "bib",
  "cls",
  "sty",
  "bst",
  "txt",
  "md",
]);
const ASSET_EXTENSIONS = new Set(["png", "jpg", "jpeg", "pdf", "eps"]);

export function findLatexNode(
  nodes: LatexFileNode[],
  path: string,
): LatexFileNode | null {
  for (const node of nodes) {
    if (node.path === path) {
      return node;
    }
    const nested = findLatexNode(node.children, path);
    if (nested) {
      return nested;
    }
  }
  return null;
}

export function treeContains(nodes: LatexFileNode[], path: string): boolean {
  return Boolean(findLatexNode(nodes, path));
}

export function flattenTree(nodes: LatexFileNode[]): LatexFileNode[] {
  return nodes.flatMap((node) => [node, ...flattenTree(node.children)]);
}

export function collectFolderPaths(nodes: LatexFileNode[]): string[] {
  return flattenTree(nodes)
    .filter((node) => node.kind === "folder")
    .map((node) => node.path);
}

export function collectAllPaths(nodes: LatexFileNode[]): string[] {
  return flattenTree(nodes).map((node) => node.path);
}

export function parentDirectory(path: string): string {
  const slash = path.lastIndexOf("/");
  return slash >= 0 ? path.slice(0, slash) : "";
}

export function joinRelativePath(directory: string, name: string): string {
  return directory ? `${directory}/${name}` : name;
}

export function fileExtension(path: string): string {
  const name = path.slice(path.lastIndexOf("/") + 1);
  const dot = name.lastIndexOf(".");
  return dot > 0 ? name.slice(dot + 1).toLowerCase() : "";
}

export function isTextFile(path: string): boolean {
  return TEXT_EXTENSIONS.has(fileExtension(path));
}

export function isAssetFile(path: string): boolean {
  return ASSET_EXTENSIONS.has(fileExtension(path));
}

export function isSupportedFile(path: string): boolean {
  return isTextFile(path) || isAssetFile(path);
}

export function sortLatexTree(
  nodes: LatexFileNode[],
  mode: LatexTreeSort,
): LatexFileNode[] {
  return [...nodes]
    .sort((left, right) => {
      if (mode === "folders" && left.kind !== right.kind) {
        return left.kind === "folder" ? -1 : 1;
      }
      return left.name.localeCompare(right.name, "zh-CN", {
        numeric: true,
        sensitivity: "base",
      });
    })
    .map((node) => ({
      ...node,
      children: sortLatexTree(node.children, mode),
    }));
}

export function filterAndSortLatexTree(
  nodes: LatexFileNode[],
  query: string,
  showUnsupported: boolean,
  mode: LatexTreeSort,
): LatexFileNode[] {
  const normalizedQuery = query.trim().toLocaleLowerCase();

  function filterAll(items: LatexFileNode[]): LatexFileNode[] {
    return sortLatexTree(
      items.flatMap((node) => {
        if (node.kind === "folder") {
          return [{ ...node, children: filterAll(node.children) }];
        }
        if (!showUnsupported && !isSupportedFile(node.path)) {
          return [];
        }
        return [{ ...node, children: [] }];
      }),
      mode,
    );
  }

  function filterNodes(items: LatexFileNode[]): LatexFileNode[] {
    const result: LatexFileNode[] = [];
    for (const node of items) {
      if (node.kind === "file") {
        if (
          (!showUnsupported && !isSupportedFile(node.path)) ||
          (normalizedQuery &&
            !node.name.toLocaleLowerCase().includes(normalizedQuery))
        ) {
          continue;
        }
        result.push({ ...node, children: [] });
        continue;
      }
      if (
        normalizedQuery &&
        node.name.toLocaleLowerCase().includes(normalizedQuery)
      ) {
        result.push({
          ...node,
          children: filterAll(node.children),
        });
        continue;
      }
      const children = filterNodes(node.children);
      if (children.length) {
        result.push({ ...node, children });
      }
    }
    return sortLatexTree(result, mode);
  }

  return filterNodes(nodes);
}
