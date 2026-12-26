export interface PaperPage {
  pageNo: number;
  width: number;
  height: number;
  text: string;
}

export interface PaperOutline {
  title: string;
  pageNo: number;
}

export interface PaperFigure {
  id: string;
  pageNo: number;
  label: string;
  caption: string;
  bbox: [number, number, number, number] | null;
}

export interface PaperDocument {
  id: string;
  title: string;
  sourcePath: string;
  pageCount: number;
  charCount: number;
  indexed: boolean;
  textLayer: boolean;
  threadId: string | null;
  pages: PaperPage[];
  outline: PaperOutline[];
  figures: PaperFigure[];
}

export interface RegisterPaperContent {
  paperId: string;
  title: string;
  textLayer: boolean;
  pages: PaperPage[];
  outline: PaperOutline[];
  figures: PaperFigure[];
}

export interface PaperAnnotation {
  id: string;
  paperId: string;
  pageNo: number;
  rects: [number, number, number, number][];
  text: string;
  createdAt: number;
}

export interface PaperQuote {
  page: number;
  text: string;
}

export interface PaperSelection {
  text: string;
  page: number;
  context: string;
  rects: [number, number, number, number][];
  popupRect: {
    left: number;
    top: number;
    right: number;
    bottom: number;
    width: number;
    height: number;
  };
}

export interface TranslationResult {
  original: string;
  text: string;
  provider: string;
  cached: boolean;
  targetLanguage: string;
}

export interface PaperQuestionResponse {
  threadId: string;
  turnId: string;
  status: string;
  answer: string;
  coverageLabel: string;
  fullTextIncluded: boolean;
}

export interface ChatMessage {
  id: number;
  role: "user" | "assistant";
  content: string;
  quotes?: PaperQuote[];
  coverageLabel?: string;
}
