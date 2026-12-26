# SciBento Paper Reader Design

## Goal

Add a lightweight, open-source desktop PDF reading workspace to SciBento's
"读论文" mode. The workspace places a full-context paper chat on the left and a
multimedia PDF reader on the right.

## Scope

- PDF.js (`pdfjs-dist`, Apache-2.0) renders local PDFs with a custom dark viewer.
- PDFs are copied into application data and deduplicated by SHA-256.
- Extracted page text, dimensions, captions, and annotations are stored locally.
- Rust owns document metadata, FTS5 search, chunking, context assembly, and
  translation caching in SQLite.
- The chat is bound to a document ID and reuses a Codex thread. Short and medium
  papers inject complete text once; long papers expose complete indexing,
  outline/digests, full-text retrieval, and a workspace `paper.md` file.
- Text selection opens a translation/explain/ask/highlight popover.
- Words use a compact local academic glossary first. Sentences use contextual
  Codex translation with a provider interface for optional offline packs.
- The right reader supports zoom, page navigation, outline, search, figure
  captions, local highlights, and page citations from chat.
- Embedded PDF audio/video is excluded from the first version. Scanned PDFs are
  detected and reported as lacking a text layer.

## Architecture

### Frontend

- `src/features/paper-reader/PaperWorkspace.vue` owns the split layout, document
  lifecycle, highlights, translation popover, and cross-pane navigation.
- `PdfReaderPane.vue` wraps a virtualized `PdfViewer.vue`, toolbar, outline and
  search results.
- `PdfPage.vue` renders one page canvas and its selectable text layer.
- `PaperChatPane.vue` renders full-context status, quick prompts, chat messages,
  citations, and quote chips.
- `pdfExtraction.ts` uses PDF.js to extract page text, dimensions and figure
  captions in batches before registering content with Rust.

### Rust

- `paper_store.rs` owns the SQLite schema, SHA-256 imports, page registration,
  chunking, FTS5 retrieval, annotations, translation cache, and paper thread IDs.
- Tauri commands expose import/get/register/search/context/annotation operations.
- `codex_bridge.rs` accepts optional paper context text and a `paper.md` mention.
- Translation commands select a local glossary entry or invoke Codex with the
  surrounding paragraph and cache the result.

### Data

- `<app_data>/papers/<sha256>/source.pdf`
- `<app_data>/papers/<sha256>/paper.md`
- `<app_data>/scibento.db`

## Error Handling

- Invalid, encrypted, or unreadable PDFs return structured user-facing errors.
- Scanned PDFs register with `text_layer = false` and markdown coverage as 0%.
- Chat is disabled until a document is loaded and indexed.
- Translation errors stay inside the selection popover and can be retried.
- External PDF links are not opened automatically.

## Testing

- Rust unit tests cover import deduplication, chunking, FTS5 context selection,
  long-document coverage, annotations, and translation cache behavior.
- Vue type/build checks cover component contracts.
- Desktop build verifies Tauri commands, dialog plugin, asset protocol and PDF.js
  worker bundling.
- Manual smoke checks use a text PDF: open, change page, select text, translate,
  ask a full-context question, and click a page citation.
