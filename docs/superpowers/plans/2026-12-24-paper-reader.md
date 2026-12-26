# Paper Reader Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Deliver a desktop split-pane paper reader with PDF rendering, full-document chat context, selection translation, and multimedia navigation.

**Architecture:** PDF.js in Vue renders and extracts documents; Rust persists documents, chunks and FTS5 index in SQLite; Codex receives complete or hierarchically retrieved paper context through the existing bridge.

**Tech Stack:** Tauri 2, Vue 3, TypeScript, PDF.js, Rust, rusqlite/FTS5, Codex app-server.

**Spec:** `docs/superpowers/specs/2026-12-24-paper-reader-design.md`

## Global Constraints

- Base desktop package must not bundle offline translation model weights.
- PDF parsing runs in PDF.js Worker; PDF JavaScript is never executed.
- Every chat turn displays real context coverage and never silently truncates.
- Existing dark desktop UI and native menus remain intact.

### Task 1: Paper persistence and context backend

**Files:** Create `src-tauri/src/paper_store.rs`; modify `src-tauri/Cargo.toml`, `src-tauri/src/lib.rs`.

**Interfaces:** Produces `PaperStore` with `import_paper`, `register_content`, `get_paper`, `get_context`, `save_annotation`, and translation cache methods.

- [ ] Write failing Rust tests for deduplicating imports, chunking, FTS retrieval and full coverage.
- [ ] Run `cargo test` and confirm failure.
- [ ] Implement SQLite schema, FTS5, context builder and Tauri commands.
- [ ] Run `cargo test`.

### Task 2: Context-aware Codex turns and translation

**Files:** Modify `src-tauri/src/codex_bridge.rs`, `src-tauri/src/lib.rs`; create `src-tauri/src/translation.rs`.

**Interfaces:** Extends `RunTurnRequest` with paper context and file mention; produces `run_paper_turn` and `translate_selection`.

- [ ] Add failing tests for paper-context prompt construction and local glossary/cache behavior.
- [ ] Run targeted tests and confirm failure.
- [ ] Implement context injection, paper thread persistence, translation provider and cache.
- [ ] Run all Rust tests.

### Task 3: PDF.js viewer and extraction

**Files:** Add `pdfjs-dist`, `@tauri-apps/plugin-dialog`; configure asset protocol; create `src/features/paper-reader/pdfExtraction.ts`, `PdfPage.vue`, `PdfViewer.vue`, `PdfReaderPane.vue`.

**Interfaces:** Reader emits `selection` and `page-change`, exposes `jumpToPage`, and supports zoom/outline/search.

- [ ] Implement page extraction and caption detection.
- [ ] Implement virtual page rendering and selectable text layer.
- [ ] Add toolbar, outline, search, page navigation and loading/error states.
- [ ] Build frontend and verify with a local text PDF.

### Task 4: Split workspace, full-context chat and translation UI

**Files:** Create `PaperWorkspace.vue`, `PaperChatPane.vue`; modify `src/App.vue`, `package.json`.

- [ ] Render split pane in "读论文" mode with remembered resize ratio.
- [ ] Implement open/import/index flow, coverage header, quick prompts, quote chips and citation jumps.
- [ ] Implement selection popover with translate/explain/ask/highlight and local result caching.
- [ ] Build frontend.

### Task 5: Desktop integration and verification

**Files:** Modify `src-tauri/tauri.conf.json`, `src-tauri/capabilities/default.json`, `README.md`.

- [ ] Register dialog plugin and asset protocol scope.
- [ ] Run frontend build, Rust tests, desktop build and native-window smoke checks.
- [ ] Launch rebuilt `scibento.exe`.
