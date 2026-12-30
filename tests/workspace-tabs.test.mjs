// node --experimental-strip-types --test tests/workspace-tabs.test.mjs
import test from "node:test";
import assert from "node:assert/strict";
import { nextTick } from "vue";
import {
  library,
  useWorkspaceTabs,
} from "../src/composables/useWorkspaceTabs.ts";

function workspace(t, tabs = [], recent = []) {
  const state = new Map([
    ["desk.tabs", JSON.stringify(tabs)],
    ["desk.recent", JSON.stringify(recent)],
  ]);
  const original = Object.getOwnPropertyDescriptor(globalThis, "localStorage");
  Object.defineProperty(globalThis, "localStorage", {
    configurable: true,
    value: {
      getItem: (key) => state.get(key),
      setItem: (key, value) => state.set(key, value),
    },
  });
  t.after(async () => {
    await nextTick();
    if (original) Object.defineProperty(globalThis, "localStorage", original);
    else delete globalThis.localStorage;
  });
  return useWorkspaceTabs(async () => true);
}

test("project navigation keeps one tab, its pin and the latest section", (t) => {
  const { go, tabs, current, pin, travel, recent } = workspace(t);
  go(library("概览", "a", "Alpha"));
  pin(current.value);
  for (const page of ["项目文件", "资源", "任务记录", "科研成果"]) {
    go(library(page, "a", "Alpha"));
    assert.equal(current.value.view, page);
    assert.equal(current.value.pinned, true);
  }
  assert.equal(tabs.value.length, 2);
  assert.equal(recent.value.length, 1);
  go(library("概览", "b", "Beta"));
  travel();
  assert.equal(current.value.view, "科研成果");
  travel();
  assert.equal(current.value.id, "home");
});

test("global results share the library tab while papers and favorites stay independent", (t) => {
  const { go, tabs } = workspace(t);
  for (const page of ["资源库", "科研成果", "任务记录", "文献库", "收藏"])
    go(library(page));
  assert.deepEqual(
    tabs.value.map((tab) => tab.title),
    ["我的论文", "资源库", "文献库", "收藏"],
  );
});

test("legacy section tabs merge without losing pins or recent Agent conversations", (t) => {
  const old = ["概览", "资源"].map((view, i) => ({
    kind: "library",
    id: "lib/a/" + view,
    project: "a",
    view,
    title: "Alpha · " + view,
    pinned: i === 1,
  }));
  const chats = ["one", "two"].map((external) => ({
    kind: "codex",
    id: "codex",
    external,
    title: external,
  }));
  const { tabs, recent } = workspace(t, old, [...chats, ...old]);
  assert.equal(tabs.value.length, 2);
  assert.equal(tabs.value[1].title, "Alpha");
  assert.equal(tabs.value[1].pinned, true);
  assert.deepEqual(
    recent.value.map((tab) => tab.title),
    ["one", "two", "Alpha"],
  );
});

test("restored chapters share a manuscript tab but sibling papers and projects stay separate", (t) => {
  const main = {
    kind: "writing",
    id: "tab1",
    external: "main",
    title: "论文",
    project: "one",
    chapter: "sections/intro.tex",
  };
  const stored = [
    main,
    { ...main, id: "tab2", chapter: "main.tex", pinned: true },
    { ...main, id: "tab3", external: "second" },
    { ...main, id: "tab4", project: "two" },
  ];
  const { tabs, recent } = workspace(t, stored, stored);
  assert.deepEqual(
    tabs.value.slice(1).map((t) => t.id),
    ["tab1", "tab3", "tab4"],
  );
  assert.equal(tabs.value[1].chapter, main.chapter);
  assert.equal(tabs.value[1].pinned, true);
  assert.equal(recent.value.length, 3);
});
