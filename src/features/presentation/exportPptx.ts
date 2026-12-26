import PptxGenJS from "pptxgenjs";
import { parseSlidevMarkdown } from "./slidev";

export async function buildPresentationPptx(
  markdown: string,
): Promise<Uint8Array> {
  const presentation = parseSlidevMarkdown(markdown);
  const pptx = new PptxGenJS();
  const square = presentation.aspectRatio === "1/1";
  if (square) {
    pptx.defineLayout({
      name: "SCIBENTO_POSTER",
      width: 10,
      height: 10,
    });
    pptx.layout = "SCIBENTO_POSTER";
  } else {
    pptx.layout = "LAYOUT_WIDE";
  }

  for (const parsedSlide of presentation.slides) {
    const slide = pptx.addSlide();
    slide.background = { color: "17191F" };
    let y = 0.55;
    const contentWidth = square ? 8.8 : 12.1;
    for (const element of parsedSlide.elements) {
      const isHeading = /^h[1-3]$/.test(element.label);
      const isImage = element.label === "image";
      const text = element.text.trim();
      if (isImage) {
        const document = new DOMParser().parseFromString(
          element.html,
          "text/html",
        );
        const source = document.querySelector("img")?.getAttribute("src") ?? "";
        if (source.startsWith("data:image/") || source.startsWith("https://")) {
          const height = square ? 2.8 : 2.4;
          await slide.addImage({
            path: source,
            x: 0.6,
            y,
            w: contentWidth,
            h: height,
            sizing: { type: "contain", w: contentWidth, h: height },
          });
          y += height + 0.25;
        }
        continue;
      }
      if (!text) {
        continue;
      }
      const fontSize = isHeading
        ? element.label === "h1"
          ? 30
          : element.label === "h2"
            ? 24
            : 20
        : 15;
      const height = isHeading ? 0.85 : 1.0;
      slide.addText(text, {
        x: 0.6,
        y,
        w: contentWidth,
        h: height,
        fontSize,
        bold: isHeading,
        color: isHeading ? "F4F6FF" : "D9DDE8",
        breakLine: false,
        margin: 0,
        valign: "top",
        fit: "shrink",
      });
      y += height + 0.12;
      if (y > (square ? 9.1 : 6.75)) {
        break;
      }
    }
    slide.addText(String(parsedSlide.index + 1), {
      x: square ? 8.8 : 12.1,
      y: square ? 9.45 : 7.05,
      w: 0.5,
      h: 0.25,
      fontSize: 9,
      color: "7D8497",
      align: "right",
      margin: 0,
    });
  }

  const output = await pptx.write({ outputType: "arraybuffer" });
  return new Uint8Array(output as ArrayBuffer);
}
