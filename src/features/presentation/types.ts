export type PresentationTemplate = "slides" | "poster" | "pptx";

export interface PresentationSummary {
  id: string;
  name: string;
  template: PresentationTemplate;
  updatedAt: number;
}

export interface PresentationProject extends PresentationSummary {
  slidesMarkdown: string;
  rootPath: string;
  pptxModel: PptxModel | null;
}

export interface PptxParagraph {
  text: string;
  level: number;
  align: "left" | "center" | "right" | "justify";
  fontSize?: number;
  bold?: boolean;
  italic?: boolean;
  bullet?: boolean;
  color?: string;
  fontFamily?: string;
}

export interface PptxElement {
  id: string;
  shapeId: number;
  name: string;
  order: number;
  type: "text" | "image" | "table" | "shape" | "chart";
  x: number;
  y: number;
  w: number;
  h: number;
  rotation: number;
  text?: string;
  paragraphs?: PptxParagraph[];
  src?: string;
  fill?: string | null;
  line?: string | null;
  textColor?: string;
  verticalAnchor?: "top" | "middle" | "bottom";
  wrap?: boolean;
  padding?: {
    top: number;
    right: number;
    bottom: number;
    left: number;
  };
  table?: { rows: string[][] };
}

export interface PptxSlide {
  index: number;
  number: number;
  background: string;
  elements: PptxElement[];
}

export interface PptxModel {
  id: string;
  title: string;
  slideWidthEmu: number;
  slideHeightEmu: number;
  aspectRatio: number;
  slides: PptxSlide[];
}

export interface PptxEdit {
  slideIndex: number;
  elementId: string;
  text?: string;
  x?: number;
  y?: number;
  w?: number;
  h?: number;
  fillColor?: string;
  textColor?: string;
}

export interface PptxEditProposal {
  summary: string;
  edits: PptxEdit[];
}

export interface ParsedSlideElement {
  index: number;
  label: string;
  text: string;
  html: string;
}

export interface ParsedSlide {
  index: number;
  title: string;
  layout: string;
  html: string;
  elements: ParsedSlideElement[];
}

export interface ParsedPresentation {
  slides: ParsedSlide[];
  aspectRatio: string;
}

export interface PresentationComment {
  id: string;
  slideIndex: number;
  elementId: string | null;
  elementIndex: number | null;
  elementLabel: string;
  elementText: string;
  text: string;
  resolved: boolean;
}

export interface PresentationEditResult {
  markdown: string;
}
