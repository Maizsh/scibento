import test from "node:test";
import assert from "node:assert/strict";
import {
  approvalOwner,
  pageKey,
  isResolvingDocument,
  sessionForPage,
} from "../src/composables/agentPages.ts";
import { home, library } from "../src/composables/useWorkspaceTabs.ts";

const a = {
  kind: "writing",
  project: "p",
  external: "A",
  id: "tab",
  title: "小论文",
};
const b = { ...a, id: "tab2", external: "B", title: "毕业论文" };
test("chapters and reopened tabs share an owner, different documents do not", () => {
  const chapter = {
    ...a,
    path: "chapters/intro.tex",
    id: "new-tab",
    title: "新标题",
  };
  assert.equal(pageKey(chapter), pageKey(a));
  const pages = [
    home,
    library(),
    library("概览", "p"),
    a,
    b,
    { ...a, kind: "paper" },
    { ...a, kind: "slides" },
    { ...a, project: "p2" },
    { kind: "file", asset: "A" },
    { kind: "file", asset: "B" },
  ];
  assert.equal(new Set(pages.map(pageKey)).size, pages.length);
  assert.equal(pageKey(library("资源", "p")), pageKey(library("概览", "p")));
});
test("only promote a provisional path on the same tab", () => {
  const loading = { ...a, path: "/paper/main.tex", external: "" };
  assert.equal(isResolvingDocument(loading, a), true);
  assert.equal(isResolvingDocument(loading, b), false);
  assert.equal(isResolvingDocument({ ...loading, path: "" }, a), false);
  assert.equal(isResolvingDocument(a, { ...b, id: a.id }), false);
});
test("restore the selected conversation only within its page", () => {
  const sessions = [
    { id: "other", page: b },
    { id: "archived", page: a, archived: true },
    { id: "new", page: a },
    { id: "first", page: a },
  ];
  for (const id of ["other", "archived", "removed"])
    assert.equal(sessionForPage(sessions, pageKey(a), id)?.id, "new");
  assert.equal(sessionForPage(sessions, pageKey(a), "first").id, "first");
  assert.equal(sessionForPage(sessions, pageKey(home), "other"), undefined);
});
test("route native workspace requests to the owning document", () => {
  const paper = { ...a, kind: "paper" },
    slides = { ...a, kind: "slides" },
    tabs = [b, paper, a, slides];
  assert.equal(approvalOwner("paper-A", tabs), paper);
  assert.equal(approvalOwner("latex-chat-A", tabs), a);
  assert.equal(approvalOwner("latex-compile-fix-B", tabs), b);
  assert.equal(approvalOwner("presentation-pptx-edit-A", tabs), slides);
  assert.equal(approvalOwner("session-unknown", tabs), undefined);
});
