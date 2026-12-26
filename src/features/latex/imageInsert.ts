import { fileExtension } from "./fileTree";
import type { LatexImageInsertOptions } from "./types";

export const DEFAULT_IMAGE_CAPTION = "图片标题";

let draggingAssetPaths: string[] = [];

export function setDraggingAssetPaths(paths: string[]) {
  draggingAssetPaths = [...paths];
}

export function getDraggingAssetPaths(): string[] {
  return [...draggingAssetPaths];
}

export function clearDraggingAssetPaths() {
  draggingAssetPaths = [];
}

export function isInsertableImagePath(path: string): boolean {
  return ["png", "jpg", "jpeg", "pdf"].includes(fileExtension(path));
}

export function imageLabelFromPath(path: string): string {
  const name = path.slice(path.lastIndexOf("/") + 1);
  const dot = name.lastIndexOf(".");
  const stem = dot > 0 ? name.slice(0, dot) : name;
  let slug = stem
    .toLocaleLowerCase()
    .replace(/[^a-z0-9_-]+/g, "-")
    .replace(/^-+|-+$/g, "");
  if (!slug) {
    let hash = 0;
    for (const character of stem) {
      hash = (hash * 31 + character.codePointAt(0)!) >>> 0;
    }
    slug = `image-${hash.toString(36)}`;
  }
  if (/^[0-9]/.test(slug)) {
    slug = `fig-${slug}`;
  }
  return `fig:${slug}`;
}

function imageWidthOption(width: number): string {
  const percent = Math.min(100, Math.max(10, Math.round(width)));
  return percent === 100
    ? "\\linewidth"
    : `${Number((percent / 100).toFixed(2))}\\linewidth`;
}

export function buildLatexImageSnippet(options: LatexImageInsertOptions): {
  code: string;
  focusText: string | null;
} {
  const caption = options.caption.trim();
  const label = options.label.trim() || imageLabelFromPath(options.path);
  const isFull = options.mode === "full";
  const environment = isFull ? "figure*" : "figure";
  const placement = isFull ? "t" : "htbp";
  const width = isFull ? "\\linewidth" : imageWidthOption(options.width);
  const captionText = caption || DEFAULT_IMAGE_CAPTION;
  const code = [
    `\\begin{${environment}}[${placement}]`,
    "  \\centering",
    `  \\includegraphics[width=${width}]{${options.path}}`,
    `  \\caption{${captionText}}`,
    `  \\label{${label}}`,
    `\\end{${environment}}`,
  ].join("\n");
  return {
    code,
    focusText: caption ? null : DEFAULT_IMAGE_CAPTION,
  };
}

export function defaultImageInsertOptions(
  path: string,
): LatexImageInsertOptions {
  return {
    path,
    width: 85,
    mode: "centered",
    caption: "",
    label: imageLabelFromPath(path),
  };
}

export function imageExtensionFromMime(mime: string): "png" | "jpg" | null {
  if (mime === "image/png") {
    return "png";
  }
  if (mime === "image/jpeg" || mime === "image/jpg") {
    return "jpg";
  }
  return null;
}

export function assetExtensionFromFileName(
  name: string,
): "png" | "jpg" | "jpeg" | "pdf" | "eps" | null {
  const match = name
    .trim()
    .toLocaleLowerCase()
    .match(/\.(png|jpe?g|pdf|eps)$/);
  return match
    ? (match[1] as "png" | "jpg" | "jpeg" | "pdf" | "eps")
    : null;
}

export function imageExtensionFromFileName(
  name: string,
): "png" | "jpg" | "jpeg" | "pdf" | null {
  const extension = assetExtensionFromFileName(name);
  return extension === "eps" ? null : extension;
}
