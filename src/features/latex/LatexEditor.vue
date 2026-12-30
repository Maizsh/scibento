<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref, watch } from "vue";
import { useAppearance } from "@/composables/useAppearance";
import { basicSetup } from "codemirror";
import {
  autocompletion,
  type CompletionContext as CmCompletionContext,
  type CompletionResult,
} from "@codemirror/autocomplete";
import { indentWithTab } from "@codemirror/commands";
import {
  HighlightStyle,
  StreamLanguage,
  syntaxHighlighting,
} from "@codemirror/language";
import { stex } from "@codemirror/legacy-modes/mode/stex";
import { Compartment, EditorSelection, EditorState } from "@codemirror/state";
import { EditorView, keymap } from "@codemirror/view";
import { tags } from "@lezer/highlight";
import type { LatexCompletionContext, LatexTextRange } from "./types";

const props = withDefaults(
  defineProps<{
    modelValue: string;
    filePath: string;
    projectKey?: string;
    readonly?: boolean;
    completionContext?: LatexCompletionContext;
  }>(),
  {
    readonly: false,
    completionContext: () => ({ citations: [], labels: [], assets: [] }),
  },
);

const emit = defineEmits<{
  line: [line: number];
  "update:modelValue": [value: string];
  "paste-image": [payload: { file: File; range: LatexTextRange }];
  "drop-assets": [payload: { paths: string[]; range: LatexTextRange }];
  "drop-files": [payload: { files: File[]; range: LatexTextRange }];
  "drop-hover": [active: boolean];
  "sync-line": [line: number];
}>();

const host = ref<HTMLDivElement | null>(null);
const languageSlot = new Compartment();
let view: EditorView | null = null;
let syncing = false;

const latexHighlight = HighlightStyle.define([
  {
    tag: [tags.keyword, tags.controlKeyword, tags.modifier],
    color: "var(--focus)",
  },
  {
    tag: [tags.string, tags.special(tags.string)],
    color: "var(--latex-success)",
  },
  {
    tag: [tags.comment, tags.lineComment, tags.blockComment],
    color: "var(--text-subtle)",
    fontStyle: "italic",
  },
  {
    tag: [tags.variableName, tags.typeName, tags.className],
    color: "var(--latex-warning)",
  },
  { tag: [tags.number, tags.bool, tags.atom], color: "var(--latex-number)" },
  { tag: tags.tagName, color: "var(--latex-tag)" },
  {
    tag: [tags.bracket, tags.punctuation, tags.operator],
    color: "var(--text-muted)",
  },
  { tag: tags.heading, color: "var(--text)", fontWeight: "700" },
]);

const { resolvedTheme } = useAppearance();
const themeSlot = new Compartment();
const editorTheme = (dark: boolean) =>
  EditorView.theme(
    {
      "&": {
        height: "100%",
        backgroundColor: "var(--bg)",
        color: "var(--text)",
        fontSize: "13px",
      },
      ".cm-scroller": {
        overflow: "auto",
        fontFamily: '"JetBrains Mono", "Cascadia Code", Consolas, monospace',
        lineHeight: "1.65",
      },
      ".cm-content": {
        padding: "10px 0 80px",
        caretColor: "var(--focus)",
      },
      ".cm-line": {
        padding: "0 14px",
      },
      ".cm-gutters": {
        borderRight: "1px solid var(--app-border)",
        backgroundColor: "var(--surface)",
        color: "var(--text-subtle)",
      },
      ".cm-lineNumbers .cm-gutterElement": {
        minWidth: "38px",
        padding: "0 9px 0 8px",
      },
      ".cm-activeLine": {
        backgroundColor: "var(--surface)",
      },
      ".cm-activeLineGutter": {
        backgroundColor: "var(--surface-strong)",
        color: "var(--text)",
      },
      "&.cm-focused": {
        outline: "none",
      },
      "&.cm-focused .cm-selectionBackground, .cm-selectionBackground, ::selection":
        {
          backgroundColor: "rgb(68 107 228 / 34%)",
        },
      ".cm-cursor, .cm-dropCursor": {
        borderLeftColor: "var(--focus)",
      },
      ".cm-matchingBracket": {
        backgroundColor: "rgb(91 127 240 / 22%)",
        outline: "1px solid rgb(143 170 255 / 42%)",
      },
      ".cm-selectionMatch": {
        backgroundColor: "var(--tint)",
      },
      ".cm-searchMatch": {
        backgroundColor: "rgb(225 168 95 / 26%)",
        outline: "1px solid rgb(225 168 95 / 50%)",
      },
      ".cm-tooltip": {
        border: "1px solid var(--app-border-strong)",
        borderRadius: "8px",
        backgroundColor: "var(--surface)",
        color: "var(--text)",
        boxShadow: "0 12px 28px rgb(0 0 0 / 35%)",
      },
      ".cm-tooltip-autocomplete > ul > li[aria-selected]": {
        backgroundColor: "var(--brand)",
        color: "#fff",
      },
      ".cm-panels": {
        borderColor: "var(--app-border)",
        backgroundColor: "var(--surface)",
        color: "var(--text)",
      },
    },
    { dark },
  );

function languageExtension() {
  return StreamLanguage.define(stex);
}

watch(resolvedTheme, (theme) => {
  view?.dispatch({
    effects: themeSlot.reconfigure(editorTheme(theme === "dark")),
  });
});

function latexCompletionSource(
  context: CmCompletionContext,
): CompletionResult | null {
  const before = context.state.sliceDoc(
    Math.max(0, context.pos - 400),
    context.pos,
  );
  const groups: Array<{
    pattern: RegExp;
    values: string[];
    type: string;
    detail: string;
  }> = [
    {
      pattern:
        /(?:\\(?:cite|citep|citet|autocite|parencite|textcite)\{[^}]*?)([A-Za-z0-9_:.\-]*)$/,
      values: props.completionContext.citations,
      type: "variable",
      detail: "文献引用",
    },
    {
      pattern:
        /(?:\\(?:ref|eqref|autoref|pageref|cref|Cref)\{[^}]*?)([A-Za-z0-9_:.\-/]*)$/,
      values: props.completionContext.labels,
      type: "constant",
      detail: "论文标签",
    },
    {
      pattern:
        /(?:\\includegraphics(?:\[[^\]]*\])?\{[^}]*?)([A-Za-z0-9_./\-]*)$/,
      values: props.completionContext.assets,
      type: "text",
      detail: "项目资源",
    },
  ];

  for (const group of groups) {
    const match = before.match(group.pattern);
    if (!match) {
      continue;
    }
    const prefix = match[1] ?? "";
    const lowerPrefix = prefix.toLowerCase();
    const options = group.values
      .filter((value) => value.toLowerCase().startsWith(lowerPrefix))
      .slice(0, 40)
      .map((value) => ({
        label: value,
        type: group.type,
        detail: group.detail,
        apply: value,
      }));
    if (!options.length) {
      return null;
    }
    return {
      from: context.pos - prefix.length,
      options,
      validFor: /^[A-Za-z0-9_:.\-/]*$/,
    };
  }
  return null;
}

function createState(content: string) {
  return EditorState.create({
    doc: content,
    extensions: [
      basicSetup,
      autocompletion({
        override: [latexCompletionSource],
        activateOnTyping: true,
        maxRenderedOptions: 30,
      }),
      keymap.of([indentWithTab]),
      syntaxHighlighting(latexHighlight),
      languageSlot.of(languageExtension()),
      EditorState.readOnly.of(props.readonly),
      EditorView.editable.of(!props.readonly),
      themeSlot.of(editorTheme(resolvedTheme.value === "dark")),
      EditorView.domEventHandlers({
        paste(event, currentView) {
          const items = Array.from(event.clipboardData?.items ?? []);
          const imageItem = items.find(
            (item) => item.kind === "file" && item.type.startsWith("image/"),
          );
          const file =
            imageItem?.getAsFile() ??
            Array.from(event.clipboardData?.files ?? []).find((candidate) =>
              candidate.type.startsWith("image/"),
            );
          if (!file) {
            return false;
          }
          event.preventDefault();
          const selection = currentView.state.selection.main;
          emit("paste-image", {
            file,
            range: { from: selection.from, to: selection.to },
          });
          return true;
        },
        dragover(event) {
          const types = Array.from(event.dataTransfer?.types ?? []);
          const acceptsFiles = types.includes("Files");
          const acceptsTreeAssets = types.includes(
            "application/x-scibento-latex-asset-paths",
          );
          if (!acceptsFiles && !acceptsTreeAssets) {
            return false;
          }
          event.preventDefault();
          if (event.dataTransfer) {
            event.dataTransfer.dropEffect = "copy";
          }
          emit("drop-hover", true);
          return true;
        },
        dragleave() {
          emit("drop-hover", false);
          return false;
        },
        dblclick(event, currentView) {
          const target = event.target as Element | null;
          const gutter = target?.closest(".cm-lineNumbers .cm-gutterElement");
          const gutterLine = gutter
            ? Number.parseInt(gutter.textContent?.trim() ?? "", 10)
            : Number.NaN;
          if (Number.isFinite(gutterLine) && gutterLine > 0) {
            event.preventDefault();
            emit("sync-line", gutterLine);
            return true;
          }
          if (!(event.ctrlKey || event.metaKey)) {
            return false;
          }
          const line = currentView.state.doc.lineAt(
            currentView.state.selection.main.head,
          ).number;
          event.preventDefault();
          emit("sync-line", line);
          return true;
        },
        drop(event, currentView) {
          const raw = event.dataTransfer?.getData(
            "application/x-scibento-latex-asset-paths",
          );
          if (raw) {
            let paths: string[] = [];
            try {
              const parsed = JSON.parse(raw);
              if (Array.isArray(parsed)) {
                paths = parsed.filter(
                  (value): value is string => typeof value === "string",
                );
              }
            } catch {
              return false;
            }
            if (!paths.length) {
              return false;
            }
            event.preventDefault();
            emit("drop-hover", false);
            const position =
              currentView.posAtCoords({ x: event.clientX, y: event.clientY }) ??
              currentView.state.selection.main.from;
            emit("drop-assets", {
              paths,
              range: { from: position, to: position },
            });
            return true;
          }
          const files = Array.from(event.dataTransfer?.files ?? []);
          if (!files.length) {
            return false;
          }
          event.preventDefault();
          emit("drop-hover", false);
          const position =
            currentView.posAtCoords({ x: event.clientX, y: event.clientY }) ??
            currentView.state.selection.main.from;
          emit("drop-files", {
            files,
            range: { from: position, to: position },
          });
          return true;
        },
      }),
      EditorView.updateListener.of((update) => {
        if (update.selectionSet || update.docChanged)
          emit(
            "line",
            update.state.doc.lineAt(update.state.selection.main.head).number,
          );
        if (
          !syncing &&
          update.view.hasFocus &&
          (update.selectionSet || update.docChanged)
        )
          localStorage.setItem(
            cursorKey(),
            String(update.state.selection.main.head),
          );
        if (update.docChanged && !syncing) {
          emit("update:modelValue", update.state.doc.toString());
        }
      }),
    ],
  });
}

function replaceDocument(content: string, resetSelection: boolean) {
  if (!view) {
    return;
  }
  syncing = true;
  view.dispatch({
    changes: {
      from: 0,
      to: view.state.doc.length,
      insert: content,
    },
    selection: resetSelection ? { anchor: 0 } : undefined,
  });
  syncing = false;
}

function focus() {
  view?.focus();
}

function getCursorLine(): number {
  if (!view) {
    return 1;
  }
  return view.state.doc.lineAt(view.state.selection.main.head).number;
}

function getPositionAtPoint(clientX: number, clientY: number): LatexTextRange {
  if (!view) {
    return { from: 0, to: 0 };
  }
  const position =
    view.posAtCoords({ x: clientX, y: clientY }) ??
    view.state.selection.main.from;
  return { from: position, to: position };
}

function goToLine(lineNumber: number) {
  if (!view) {
    return;
  }
  const line = Math.min(
    Math.max(1, Math.round(lineNumber)),
    view.state.doc.lines,
  );
  const info = view.state.doc.line(line);
  view.dispatch({
    selection: { anchor: info.from },
    effects: EditorView.scrollIntoView(info.from, { y: "center" }),
  });
  view.focus();
}

function insertBlock(
  content: string,
  range?: LatexTextRange,
  focusText?: string | null,
) {
  if (!view) {
    return false;
  }
  const doc = view.state.doc;
  const main = view.state.selection.main;
  let from = Math.min(doc.length, Math.max(0, range?.from ?? main.from));
  let to = Math.min(doc.length, Math.max(0, range?.to ?? main.to));
  if (from > to) {
    [from, to] = [to, from];
  }
  const fromLine = doc.lineAt(from);
  const toLine = doc.lineAt(to);
  const lineText = doc.sliceString(fromLine.from, toLine.to);
  const replaceEmptyLine = lineText.trim().length === 0;
  const changeFrom = replaceEmptyLine ? fromLine.from : from;
  const changeTo = replaceEmptyLine ? toLine.to : to;
  const leading = replaceEmptyLine ? "" : "\n\n";
  const following = doc.sliceString(
    changeTo,
    Math.min(doc.length, changeTo + 2),
  );
  let trailing = "\n";
  if (replaceEmptyLine) {
    trailing =
      following.startsWith("\n") || changeTo === doc.length ? "" : "\n";
    if (changeTo === doc.length && changeFrom > 0) {
      trailing = "\n";
    }
  } else if (!following.startsWith("\n")) {
    trailing = "\n\n";
  } else if (!following.startsWith("\n\n")) {
    trailing = "\n";
  }
  const insertion = `${leading}${content}${trailing}`;
  const contentStart = changeFrom + leading.length;
  const placeholderIndex = focusText ? content.indexOf(focusText) : -1;
  const selection =
    placeholderIndex >= 0 && focusText
      ? EditorSelection.range(
          contentStart + placeholderIndex,
          contentStart + placeholderIndex + focusText.length,
        )
      : EditorSelection.cursor(contentStart + content.length);
  view.dispatch({
    changes: { from: changeFrom, to: changeTo, insert: insertion },
    selection,
    effects: EditorView.scrollIntoView(selection.from, { y: "center" }),
  });
  view.focus();
  return true;
}

function replaceLineRange(
  startLine: number,
  endLine: number,
  expectedOriginal: string,
  replacement: string,
): boolean {
  if (!view || view.state.doc.lines === 0) {
    return false;
  }
  const start = Math.min(
    view.state.doc.lines,
    Math.max(1, Math.round(startLine)),
  );
  const end = Math.min(
    view.state.doc.lines,
    Math.max(start, Math.round(endLine)),
  );
  const first = view.state.doc.line(start);
  const last = view.state.doc.line(end);
  const current = view.state.doc.sliceString(first.from, last.to);
  if (current !== expectedOriginal.replace(/\r\n/g, "\n")) {
    return false;
  }
  const selection = EditorSelection.cursor(first.from + replacement.length);
  view.dispatch({
    changes: { from: first.from, to: last.to, insert: replacement },
    selection,
    effects: EditorView.scrollIntoView(selection.from, { y: "center" }),
  });
  view.focus();
  return true;
}

watch(
  () => props.modelValue,
  (value) => {
    if (view && value !== view.state.doc.toString()) {
      replaceDocument(value, false);
    }
  },
);

watch(
  () => props.filePath,
  () => {
    if (view) {
      view.dispatch({
        effects: languageSlot.reconfigure(languageExtension()),
      });
      replaceDocument(props.modelValue, true);
      restoreCursor();
    }
  },
);

function cursorKey() {
  return "desk.cursor." + props.projectKey + "/" + props.filePath;
}
function restoreCursor() {
  const pos = Number(localStorage.getItem(cursorKey()));
  if (view && pos > 0 && pos <= view.state.doc.length)
    view.dispatch({ selection: { anchor: pos }, scrollIntoView: true });
}
onMounted(() => {
  if (!host.value) {
    return;
  }
  view = new EditorView({
    state: createState(props.modelValue),
    parent: host.value,
  });
  restoreCursor();
});

onBeforeUnmount(() => {
  view?.destroy();
  view = null;
});

function insertInline(text: string) {
  if (!view) return;
  const pos = view.state.selection.main.head;
  view.dispatch({
    changes: { from: pos, insert: text },
    selection: { anchor: pos + text.length },
    scrollIntoView: true,
  });
  view.focus();
}
function selectText() {
  if (!view) return "";
  const { from, to } = view.state.selection.main;
  return view.state.sliceDoc(from, to);
}
defineExpose({
  insertInline,
  selectText,
  focus,
  getCursorLine,
  getPositionAtPoint,
  goToLine,
  insertBlock,
  replaceLineRange,
});
</script>

<template>
  <div ref="host" class="latex-code-editor"></div>
</template>

<style scoped>
.latex-code-editor {
  width: 100%;
  height: 100%;
  min-width: 0;
  min-height: 0;
  overflow: hidden;
  background: var(--bg);
}

.latex-code-editor :deep(.cm-editor) {
  width: 100%;
  height: 100%;
}
</style>
