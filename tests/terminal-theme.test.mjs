import test from "node:test";
import assert from "node:assert/strict";
import { createRequire } from "node:module";
import { observePalette } from "../src/features/codex/terminalTheme.ts";

const { Terminal } = createRequire(import.meta.url)("@xterm/xterm");

test("palette reports respect CLI opt-in and preserve the active buffer", async (t) => {
  const terminal = new Terminal();
  t.after(() => terminal.dispose());
  const sent = [];
  terminal.onData((s) => sent.push(s));
  const write = (data) =>
    new Promise((resolve) => terminal.write(data, resolve));
  let mode = "dark";
  const notify = observePalette(terminal, () => mode);
  await write("draft 42\x1b[?996n");
  notify();
  assert.deepEqual(sent, ["\x1b[?997;1n"]);
  await write("\x1b[?203");
  await write("1;2004h");
  assert.ok(terminal.modes.bracketedPasteMode);
  mode = "light";
  terminal.options.theme = { background: "#ffffff" };
  notify();
  await write("\x1b[?2031l");
  notify();
  assert.deepEqual(sent, ["\x1b[?997;1n", "\x1b[?997;2n"]);
  assert.equal(
    terminal.buffer.active.getLine(0).translateToString(true),
    "draft 42",
  );
});
