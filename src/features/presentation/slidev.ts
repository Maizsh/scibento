import { parseSync } from "@slidev/parser";
import { convertFileSrc } from "@tauri-apps/api/core";
import DOMPurify from "dompurify";
import { marked } from "marked";
import type {
  ParsedPresentation,
  ParsedSlide,
} from "./types";

function renderMarkdown(markdown: string, rootPath?: string): Element[] {
  const html = marked.parse(markdown, {
    async: false,
    breaks: true,
    gfm: true,
  });
  const sanitized = DOMPurify.sanitize(String(html), {
    FORBID_TAGS: ["style", "iframe", "object", "embed", "form", "input", "script"],
    FORBID_ATTR: ["style", "onerror", "onclick"],
  });
  const root = document.createElement("div");
  root.innerHTML = sanitized;
  if (rootPath) {
    root.querySelectorAll<HTMLImageElement>("img").forEach((image) => {
      const source = image.getAttribute("src") ?? "";
      if (source.startsWith("assets/")) {
        const relative = source.replace(/^assets\//, "");
        const normalizedRoot = rootPath.replace(/\\/g, "/").replace(/\/$/, "");
        image.setAttribute(
          "src",
          convertFileSrc(`${normalizedRoot}/assets/${relative}`),
        );
      }
    });
  }
  return Array.from(root.children);
}

export function parseSlidevMarkdown(
  markdown: string,
  rootPath?: string,
): ParsedPresentation {
  const parsed = parseSync(markdown, "slides.md");
  const slides: ParsedSlide[] = [];
  for (const source of parsed.slides) {
    if (source.frontmatter?.disabled) {
      continue;
    }
    const blockElements = renderMarkdown(source.content, rootPath);
    const elements = blockElements.map((element, index) => ({
      index,
      label:
        element.tagName.toLowerCase() === "img"
          ? "image"
          : element.tagName.toLowerCase(),
      text: (element.textContent ?? "").replace(/\s+/g, " ").trim().slice(0, 1200),
      html: element.outerHTML,
    }));
    const heading = blockElements.find((element) =>
      /^h[1-3]$/i.test(element.tagName),
    );
    slides.push({
      index: slides.length,
      title:
        source.title?.trim() ||
        heading?.textContent?.trim() ||
        `幻灯片 ${slides.length + 1}`,
      layout: String(source.frontmatter?.layout ?? "default"),
      html: blockElements.map((element) => element.outerHTML).join(""),
      elements,
    });
  }
  const aspectRatio = String(
    parsed.slides[0]?.frontmatter?.aspectRatio ?? "16/9",
  );
  return { slides, aspectRatio };
}
