import test from "node:test";
import assert from "node:assert/strict";
import { selectTool } from "../src/composables/agentTools.ts";

test("switching tools preserves both independent terminals", () => {
  const pages = new Map();
  selectTool(pages, "paper", "codex");
  const page = pages.get("paper");
  const codex = page.terminals[0];
  codex.running = true;
  selectTool(pages, "paper", "agy");
  const agy = page.terminals[1];
  agy.running = true;
  selectTool(pages, "paper", "agent");
  assert.equal(page.active, "agent");
  assert.ok(page.terminals.every((item) => item.running));
  selectTool(pages, "paper", "codex");
  assert.equal(page.terminals.length, 2);
  assert.equal(page.terminals[0], codex);
  codex.running = false;
  assert.ok(agy.running);
});

test("closing a page leaves other pages and their active tools intact", () => {
  const pages = new Map();
  selectTool(pages, "a", "codex");
  selectTool(pages, "b", "codex");
  pages.get("b").terminals[0].running = true;
  selectTool(pages, "a", "agent");
  assert.equal(pages.get("a").terminals[0].running, false);
  pages.delete("a");
  assert.equal(pages.get("b").active, "codex");
  assert.ok(pages.get("b").terminals[0].running);
});
