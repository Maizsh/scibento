# Repository Guidelines

## Project Structure & Module Organization

SciBento is a Tauri 2 desktop app with a Vue 3 and TypeScript frontend. Start at `src/App.vue` for the application shell. Keep feature-specific code in `src/features/` under `codex/`, `latex/`, `paper-reader/`, or `presentation/`. Put shared UI in `src/components/` and reusable Vue logic in `src/composables/`. Fonts live in `src/assets/fonts/` and PDF.js resources in `public/pdfjs/`.

The Rust backend lives in `src-tauri/src/`. Keep process execution, workspace isolation, JSON-RPC, and approval decisions in Rust. Call Tauri commands from Vue and register new commands in `lib.rs`.

## Build, Test, and Development Commands

Run `npm ci` at the repository root. Desktop builds and Rust tests require stable Rust, Tauri platform dependencies, and the sidecars listed in `src-tauri/tauri.conf.json`. Place Codex, Tectonic, and uv in `src-tauri/binaries/` with target-specific names such as `uv-x86_64-pc-windows-msvc.exe`.

- `npm run desktop` launches the native app in development mode.
- `npm run dev` starts the Vite frontend alone.
- `npm run build` type-checks Vue and TypeScript, then builds the frontend.
- `npm run desktop:build` creates a debug executable without an installer.
- `cargo test --manifest-path src-tauri/Cargo.toml` runs Rust tests.
- `cargo fmt --manifest-path src-tauri/Cargo.toml -- --check` checks Rust formatting.

## Coding Style & Naming Conventions

Use two-space indentation, double quotes, and semicolons in TypeScript. Write Vue components with `<script setup lang="ts">` and PascalCase filenames such as `SettingsDialog.vue`. Name composables like `useAppearance.ts`. Use four spaces and snake_case for Rust functions and modules.

## Testing Guidelines

Add inline Rust `#[test]` cases alongside the affected implementation. Name tests after observable behavior, such as `context_file_is_confined_to_the_thread_workspace`. No frontend test runner or coverage threshold is configured. For UI changes, run `npm run build` and exercise the affected workflow in `npm run desktop`.

## Commit & Pull Request Guidelines

The sole commit uses `feat: initial SciBento desktop application`. Follow that short, type-prefixed style. In pull requests, describe the behavior change, link relevant issues, and list checks performed. Include screenshots for visible changes and flag any new sidecar requirements.
