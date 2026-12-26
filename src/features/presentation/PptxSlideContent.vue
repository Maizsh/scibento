<script setup lang="ts">
import { computed } from "vue";
import { convertFileSrc } from "@tauri-apps/api/core";
import type {
  PptxElement,
  PptxModel,
  PptxParagraph,
  PptxSlide,
} from "./types";

const props = withDefaults(
  defineProps<{
    slide: PptxSlide;
    model: PptxModel;
    rootPath: string;
    selectedElement?: {
      slideIndex: number;
      elementId: string;
    } | null;
    interactive?: boolean;
  }>(),
  {
    selectedElement: null,
    interactive: true,
  },
);

const emit = defineEmits<{
  "select-element": [payload: {
    slideIndex: number;
    element: PptxElement;
  }];
}>();

const fontFactor = computed(
  () => 100 / ((props.model.slideWidthEmu / 914400) * 72),
);

function assetUrl(source: string): string {
  if (!source || /^(https?:|data:|blob:)/.test(source)) {
    return source;
  }
  const root = props.rootPath.replace(/\\/g, "/").replace(/\/$/, "");
  return convertFileSrc(`${root}/${source}`);
}

function elementStyle(element: PptxElement): Record<string, string> {
  const style: Record<string, string> = {
    left: `${element.x * 100}%`,
    top: `${element.y * 100}%`,
    width: `${Math.max(0.002, element.w) * 100}%`,
    height: `${Math.max(0.002, element.h) * 100}%`,
    transform: element.rotation ? `rotate(${element.rotation}deg)` : "none",
    background: element.fill ?? "transparent",
    borderColor: element.line ?? "transparent",
  };
  if (element.padding) {
    style.padding = [
      `${element.padding.top * 100}cqh`,
      `${element.padding.right * 100}cqw`,
      `${element.padding.bottom * 100}cqh`,
      `${element.padding.left * 100}cqw`,
    ].join(" ");
  }
  style.justifyContent = {
    top: "flex-start",
    middle: "center",
    bottom: "flex-end",
  }[element.verticalAnchor ?? "top"];
  return style;
}

function fontStack(name?: string): string {
  const safeName = name?.replace(/["']/g, "").trim();
  return safeName
    ? `"${safeName}", "Inter", "HarmonyOS Sans SC", sans-serif`
    : '"Inter", "HarmonyOS Sans SC", sans-serif';
}

function textStyle(
  element: PptxElement,
  paragraph: PptxParagraph,
): Record<string, string> {
  const fontSize = (paragraph.fontSize ?? 18) * fontFactor.value;
  return {
    fontSize: `${Number(fontSize.toFixed(4))}cqw`,
    fontWeight: paragraph.bold ? "700" : "400",
    fontStyle: paragraph.italic ? "italic" : "normal",
    color: paragraph.color ?? element.textColor ?? "#111827",
    fontFamily: fontStack(paragraph.fontFamily),
    textAlign: paragraph.align ?? "left",
  };
}

function selectElement(element: PptxElement) {
  if (!props.interactive) {
    return;
  }
  emit("select-element", {
    slideIndex: props.slide.index,
    element,
  });
}
</script>

<template>
  <div
    class="pptx-slide-content"
    :class="{ static: !interactive }"
    :style="{ background: slide.background }"
  >
    <div
      v-for="element in slide.elements"
      :key="element.id"
      class="pptx-element"
      :class="[
        `type-${element.type}`,
        {
          selected:
            interactive &&
            selectedElement?.slideIndex === slide.index &&
            selectedElement?.elementId === element.id,
          'no-wrap': element.type === 'text' && element.wrap === false,
        },
      ]"
      :style="elementStyle(element)"
      :role="interactive ? 'button' : undefined"
      :tabindex="interactive ? 0 : undefined"
      :title="interactive ? element.name : undefined"
      @click="selectElement(element)"
      @keydown.enter.prevent="selectElement(element)"
    >
      <template v-if="element.type === 'text'">
        <p
          v-for="(paragraph, index) in element.paragraphs ?? []"
          :key="index"
          :style="textStyle(element, paragraph)"
          :class="[
            `level-${paragraph.level}`,
            { 'has-bullet': paragraph.bullet },
          ]"
        >
          {{ paragraph.text }}
        </p>
      </template>
      <img
        v-else-if="element.type === 'image' && element.src"
        :src="assetUrl(element.src)"
        :alt="element.name"
        draggable="false"
      />
      <table v-else-if="element.type === 'table' && element.table">
        <tbody>
          <tr v-for="(row, rowIndex) in element.table.rows" :key="rowIndex">
            <td v-for="(cell, cellIndex) in row" :key="cellIndex">
              {{ cell }}
            </td>
          </tr>
        </tbody>
      </table>
      <div v-else-if="element.type === 'chart'" class="pptx-chart-placeholder">
        {{ element.text }}
      </div>
    </div>
  </div>
</template>

<style scoped>
.pptx-slide-content {
  position: relative;
  width: 100%;
  height: 100%;
  overflow: hidden;
  container-type: size;
}

.pptx-slide-content.static {
  pointer-events: none;
}

.pptx-element {
  position: absolute;
  box-sizing: border-box;
  min-width: 2px;
  min-height: 2px;
  overflow: visible;
  border: 1px solid transparent;
  outline: none;
  cursor: pointer;
  transform-origin: center;
}

.static .pptx-element {
  cursor: inherit;
}

.pptx-element:hover {
  box-shadow: inset 0 0 0 1px rgb(86 111 190 / 72%);
}

.pptx-element.selected,
.pptx-element:focus-visible {
  box-shadow:
    inset 0 0 0 1.5px #6e86d2,
    0 0 0 2px rgb(86 111 190 / 24%);
}

.pptx-element.type-text {
  display: flex;
  flex-direction: column;
  justify-content: center;
  gap: 0.12em;
  padding: 0.15em;
}

.pptx-element.type-text.no-wrap p {
  white-space: pre;
}

.pptx-element.type-text p {
  margin: 0;
  line-height: 1.16;
  white-space: pre-wrap;
  overflow-wrap: anywhere;
}

.pptx-element.type-text p.has-bullet::before {
  display: inline-block;
  width: 1em;
  margin-right: 0.15em;
  content: "•";
}

.pptx-element.type-text p.level-1 {
  padding-left: 1.2em;
}

.pptx-element.type-text p.level-2 {
  padding-left: 2.4em;
}

.pptx-element.type-text p.level-3 {
  padding-left: 3.6em;
}

.pptx-element.type-image img {
  display: block;
  width: 100%;
  height: 100%;
  object-fit: fill;
  pointer-events: none;
  user-select: none;
}

.pptx-element.type-table {
  padding: 1px;
  background: #fff;
}

.pptx-element table {
  width: 100%;
  height: 100%;
  border-collapse: collapse;
  table-layout: fixed;
  color: #111827;
  font-size: 1.1cqw;
}

.pptx-element td {
  padding: 0.3em 0.5em;
  border: 1px solid #b9bec9;
  vertical-align: middle;
  overflow-wrap: anywhere;
}

.pptx-chart-placeholder {
  display: grid;
  width: 100%;
  height: 100%;
  padding: 8px;
  place-items: center;
  border: 1px dashed #7b8498;
  background: rgb(255 255 255 / 82%);
  color: #293142;
  font-size: 1.3cqw;
  text-align: center;
}
</style>
