import * as pdfjsLib from "pdfjs-dist/legacy/build/pdf.mjs";
import pdfWorkerUrl from "pdfjs-dist/legacy/build/pdf.worker.min.mjs?url";
import type { PDFDocumentProxy } from "pdfjs-dist";
import type { PaperFigure, PaperOutline, PaperPage } from "./types";

pdfjsLib.GlobalWorkerOptions.workerSrc = pdfWorkerUrl;

export interface ExtractedPaperContent {
  title: string;
  textLayer: boolean;
  pages: PaperPage[];
  outline: PaperOutline[];
  figures: PaperFigure[];
}

export interface ExtractionProgress {
  current: number;
  total: number;
  stage: "outline" | "pages";
}

interface RenderableTextItem {
  str?: unknown;
  transform?: unknown;
  width?: unknown;
  height?: unknown;
  hasEOL?: unknown;
}

interface TextLine {
  text: string;
  x: number;
  y: number;
  width: number;
  height: number;
}

interface PdfOutlineNode {
  title: string;
  dest: string | unknown[] | null;
  items?: PdfOutlineNode[];
}

export function loadPdfDocument(source: string | Uint8Array) {
  const baseUrl = import.meta.env.BASE_URL.endsWith("/")
    ? import.meta.env.BASE_URL
    : `${import.meta.env.BASE_URL}/`;
  const commonOptions = {
    useSystemFonts: true,
    cMapUrl: `${baseUrl}pdfjs/cmaps/`,
    cMapPacked: true,
    standardFontDataUrl: `${baseUrl}pdfjs/standard_fonts/`,
  };
  if (typeof source === "string") {
    return pdfjsLib.getDocument({
      url: source,
      ...commonOptions,
    });
  }
  return pdfjsLib.getDocument({
    data: source,
    ...commonOptions,
  });
}

export async function extractPaperContent(
  pdf: PDFDocumentProxy,
  onProgress?: (progress: ExtractionProgress) => void,
): Promise<ExtractedPaperContent> {
  const total = pdf.numPages;
  onProgress?.({ current: 0, total, stage: "outline" });
  const [metadata, rawOutline] = await Promise.all([
    pdf.getMetadata().catch(() => null),
    pdf.getOutline().catch(() => null) as Promise<PdfOutlineNode[] | null>,
  ]);
  const outline = rawOutline ? await flattenOutline(pdf, rawOutline) : [];
  const pages: PaperPage[] = [];
  const figures: PaperFigure[] = [];

  for (let pageNo = 1; pageNo <= total; pageNo += 1) {
    onProgress?.({ current: pageNo, total, stage: "pages" });
    const page = await pdf.getPage(pageNo);
    const viewport = page.getViewport({ scale: 1 });
    const textContent = await page.getTextContent();
    const lines = reconstructLines(textContent.items as RenderableTextItem[]);
    const text = normalizePageText(lines.map((line) => line.text).join("\n"));
    pages.push({
      pageNo,
      width: viewport.width,
      height: viewport.height,
      text,
    });

    const pageFigures = detectFigures(pageNo, lines, viewport.width, viewport.height);
    figures.push(...pageFigures);
  }

  const info = metadata?.info as { Title?: unknown } | undefined;
  const title = typeof info?.Title === "string" ? info.Title.trim() : "";
  return {
    title,
    textLayer: pages.some((page) => page.text.trim().length > 20),
    pages,
    outline,
    figures,
  };
}

async function flattenOutline(
  pdf: PDFDocumentProxy,
  entries: PdfOutlineNode[],
): Promise<PaperOutline[]> {
  const result: PaperOutline[] = [];
  const visit = async (items: PdfOutlineNode[]) => {
    for (const entry of items) {
      let destination = entry.dest;
      if (typeof destination === "string") {
        destination = await pdf.getDestination(destination).catch(() => null);
      }
      let pageNo = 1;
      if (Array.isArray(destination) && destination.length > 0) {
        const reference = destination[0];
        try {
          pageNo = (await pdf.getPageIndex(reference as never)) + 1;
        } catch {
          pageNo = 1;
        }
      }
      const title = entry.title?.trim();
      if (title) {
        result.push({ title, pageNo });
      }
      if (entry.items?.length) {
        await visit(entry.items);
      }
    }
  };
  await visit(entries);
  return result;
}

function reconstructLines(items: RenderableTextItem[]): TextLine[] {
  const lines: TextLine[] = [];
  let current: TextLine | null = null;
  let lastRight = 0;

  const pushCurrent = () => {
    if (current?.text.trim()) {
      current.text = current.text.replace(/\s+/g, " ").trim();
      lines.push(current);
    }
    current = null;
    lastRight = 0;
  };

  for (const item of items) {
    if (typeof item.str !== "string") {
      continue;
    }
    const transform = Array.isArray(item.transform)
      ? item.transform.filter((value): value is number => typeof value === "number")
      : [];
    const x: number = transform[4] ?? current?.x ?? 0;
    const y: number = transform[5] ?? current?.y ?? 0;
    const height =
      typeof item.height === "number" && item.height > 0
        ? item.height
        : Math.max(8, Math.abs(transform[3] ?? 10));
    const width = typeof item.width === "number" ? Math.max(0, item.width) : 0;

    if (!current || Math.abs(y - current.y) > Math.max(3, height * 0.55)) {
      pushCurrent();
      current = {
        text: item.str,
        x,
        y,
        width,
        height,
      };
    } else {
      const gap = x - lastRight;
      if (
        gap > Math.max(1.5, height * 0.15) &&
        !/\s$/.test(current.text) &&
        !/^\s/.test(item.str)
      ) {
        current.text += " ";
      }
      current.text += item.str;
      current.x = Math.min(current.x, x);
      current.width = Math.max(current.width, x + width - current.x);
      current.height = Math.max(current.height, height);
    }
    lastRight = Math.max(lastRight, x + width);
    if (item.hasEOL === true) {
      pushCurrent();
    }
  }
  pushCurrent();
  return lines;
}

function normalizePageText(text: string): string {
  return text
    .replace(/\u0000/g, "")
    .replace(/[ \t]+\n/g, "\n")
    .replace(/\n{3,}/g, "\n\n")
    .trim();
}

function detectFigures(
  pageNo: number,
  lines: TextLine[],
  pageWidth: number,
  pageHeight: number,
): PaperFigure[] {
  const figures: PaperFigure[] = [];
  const captionPattern =
    /^(Supplementary\s+Figure|Figure|Fig\.?|Table)\s+([A-Za-z]?\d+[A-Za-z]?)\s*[:.\-–—]?\s*(.*)$/i;

  for (let index = 0; index < lines.length; index += 1) {
    const line = lines[index];
    const match = line.text.match(captionPattern);
    if (!match) {
      continue;
    }
    const prefix = match[1].toLowerCase().startsWith("tab") ? "Table" : "Figure";
    const label = `${prefix} ${match[2]}`;
    const continuation = lines
      .slice(index + 1, index + 3)
      .map((candidate) => candidate.text)
      .filter((candidate) => candidate.length > 20)
      .join(" ");
    const caption = `${match[0]}${continuation ? ` ${continuation}` : ""}`.trim();
    const left = clamp((line.x - 6) / pageWidth, 0, 1);
    const top = clamp((line.y - line.height * 1.2) / pageHeight, 0, 1);
    const right = clamp((line.x + Math.max(line.width, 160) + 6) / pageWidth, 0, 1);
    const bottom = clamp((line.y + line.height * 0.6) / pageHeight, 0, 1);
    figures.push({
      id: `p${pageNo}-figure-${figures.length + 1}`,
      pageNo,
      label,
      caption,
      bbox: [left, top, right, bottom],
    });
  }
  return figures;
}

function clamp(value: number, min: number, max: number): number {
  return Math.min(max, Math.max(min, value));
}
