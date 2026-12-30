export type LatexTemplate = "zh_article" | "en_article" | "thesis" | "folder";

export interface LatexProjectSummary {
  id: string;
  name: string;
  template: LatexTemplate;
  updatedAt: number;
  rootPath: string;
  isExternal: boolean;
}

export interface LatexFileNode {
  path: string;
  name: string;
  kind: "file" | "folder";
  children: LatexFileNode[];
}

export interface LatexProject extends LatexProjectSummary {
  mainFile: string;
  files: LatexFileNode[];
  pdfPath: string | null;
  lastCompiledAt: number | null;
}

export interface LatexEntryMutation {
  paths: string[];
  updatedReferences: number;
}

export interface LatexImageInsertOptions {
  path: string;
  width: number;
  mode: "centered" | "full";
  caption: string;
  label: string;
}

export interface LatexTextRange {
  from: number;
  to: number;
}

export interface LatexDiagnostic {
  severity: "error" | "warning";
  file: string | null;
  line: number | null;
  message: string;
}

export interface LatexBuildResult {
  success: boolean;
  cancelled: boolean;
  exitCode: number | null;
  pdfPath: string | null;
  diagnostics: LatexDiagnostic[];
  log: string[];
  durationMs: number;
}

export interface LatexBuildProgressPayload {
  projectId: string;
  line: string;
}

export interface LatexCompletionContext {
  citations: string[];
  labels: string[];
  assets: string[];
}

export interface LatexForwardSync {
  page: number;
  x: number;
  y: number;
  line: number;
}

export interface LatexReverseSync {
  path: string;
  line: number;
  x: number;
  y: number;
}

export interface LatexEditProposal {
  path: string;
  startLine: number;
  endLine: number;
  original: string;
  replacement: string;
}

export interface LatexCompileFixProposal {
  summary: string;
  edits: LatexEditProposal[];
}

export interface LatexChatResponse {
  threadId: string;
  status: string;
  answer: string;
}

export interface LatexTreeChange {
  openPath?: string | null;
  updatedReferences?: number;
}
