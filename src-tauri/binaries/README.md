# binaries

Place target-specific sidecars in this directory before running or bundling:

- `codex-<target-triple>` (`codex-<target-triple>.exe` on Windows)
- `codex-code-mode-host-<target-triple>` (add `.exe` on Windows), from the same distribution as Codex
- `tectonic-<target-triple>` (`tectonic-<target-triple>.exe` on Windows)
- `uv-<target-triple>` (`uv-<target-triple>.exe` on Windows)

The entries in `tauri.conf.json` intentionally omit the target suffix; Tauri resolves it at build time.
