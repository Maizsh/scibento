<script setup lang="ts">
import { computed } from "vue";
import {
  ChevronLeft,
  ChevronRight,
  MonitorPlay,
} from "lucide-vue-next";
import type {
  ParsedSlide,
  ParsedSlideElement,
} from "./types";

const props = defineProps<{
  slides: ParsedSlide[];
  activeSlideIndex: number;
  selectedElement: {
    slideIndex: number;
    elementIndex: number;
  } | null;
  aspectRatio: string;
}>();

const emit = defineEmits<{
  "select-slide": [index: number];
  "select-element": [payload: {
    slideIndex: number;
    element: ParsedSlideElement;
  }];
}>();

const activeSlide = computed(
  () => props.slides[props.activeSlideIndex] ?? props.slides[0] ?? null,
);
const canvasStyle = computed(() => ({
  aspectRatio: props.aspectRatio.replace("-", " / "),
}));

function selectElement(element: ParsedSlideElement) {
  if (!activeSlide.value) {
    return;
  }
  emit("select-element", {
    slideIndex: activeSlide.value.index,
    element,
  });
}
</script>

<template>
  <section class="presentation-canvas" aria-label="Slidev 幻灯片预览">
    <aside class="slide-thumbnails" aria-label="幻灯片列表">
      <button
        v-for="slide in slides"
        :key="slide.index"
        type="button"
        class="slide-thumbnail"
        :class="{ active: slide.index === activeSlideIndex }"
        @click="emit('select-slide', slide.index)"
      >
        <span class="thumbnail-number">{{ slide.index + 1 }}</span>
        <span class="thumbnail-content">
          <strong>{{ slide.title }}</strong>
          <small>{{ slide.elements.length }} 个元素</small>
        </span>
      </button>
    </aside>

    <div class="slide-stage">
      <header v-if="activeSlide" class="slide-stage-toolbar">
        <button
          type="button"
          aria-label="上一页"
          :disabled="activeSlideIndex <= 0"
          @click="emit('select-slide', activeSlideIndex - 1)"
        >
          <ChevronLeft :size="17" />
        </button>
        <span>{{ activeSlideIndex + 1 }} / {{ slides.length }}</span>
        <button
          type="button"
          aria-label="下一页"
          :disabled="activeSlideIndex >= slides.length - 1"
          @click="emit('select-slide', activeSlideIndex + 1)"
        >
          <ChevronRight :size="17" />
        </button>
      </header>

      <div v-if="activeSlide" class="slide-stage-scroll">
        <div
          class="slide-canvas-card"
          :class="{ poster: aspectRatio === '1/1' }"
          :style="canvasStyle"
        >
          <div v-if="!activeSlide.elements.length" class="slide-empty">
            <MonitorPlay :size="28" aria-hidden="true" />
            <span>当前幻灯片没有可显示内容</span>
          </div>
          <div
            v-for="element in activeSlide.elements"
            :key="`${activeSlide.index}-${element.index}`"
            class="slide-element"
            :class="{
              selected:
                selectedElement?.slideIndex === activeSlide.index &&
                selectedElement?.elementIndex === element.index,
            }"
            role="button"
            tabindex="0"
            :data-element-index="element.index"
            :aria-label="`选择元素 ${element.label}`"
            @click="selectElement(element)"
            @keydown.enter.prevent="selectElement(element)"
            v-html="element.html"
          ></div>
        </div>
      </div>
    </div>
  </section>
</template>

<style scoped>
.presentation-canvas {
  display: grid;
  grid-template-columns: 176px minmax(0, 1fr);
  width: 100%;
  height: 100%;
  min-width: 0;
  min-height: 0;
  overflow: hidden;
  background: #171717;
  color: #e5e5e5;
}

.slide-thumbnails {
  min-height: 0;
  padding: 8px;
  overflow: auto;
  border-right: 1px solid #303030;
  background: #1d1d1d;
}

.slide-thumbnail {
  display: grid;
  grid-template-columns: 24px minmax(0, 1fr);
  align-items: center;
  gap: 7px;
  width: 100%;
  margin-bottom: 5px;
  padding: 8px 7px;
  border: 1px solid transparent;
  border-radius: 7px;
  background: #24252a;
  color: #b9b9b9;
  cursor: pointer;
  text-align: left;
}

.slide-thumbnail:hover {
  background: #2c2e35;
}

.slide-thumbnail.active {
  border-color: #5a70b3;
  background: #29344f;
  color: #f0f3ff;
}

.thumbnail-number {
  color: #7f879b;
  font-size: 10px;
  text-align: center;
}

.thumbnail-content {
  display: grid;
  gap: 2px;
  min-width: 0;
}

.thumbnail-content strong,
.thumbnail-content small {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.thumbnail-content strong {
  font-size: 11px;
  font-weight: 600;
}

.thumbnail-content small {
  color: #777e91;
  font-size: 9px;
}

.slide-stage {
  display: grid;
  grid-template-rows: 40px minmax(0, 1fr);
  min-width: 0;
  min-height: 0;
}

.slide-stage-toolbar {
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 7px;
  border-bottom: 1px solid #2f3036;
  background: #202126;
  color: #9397a4;
  font-size: 10px;
}

.slide-stage-toolbar button {
  display: grid;
  width: 27px;
  height: 27px;
  padding: 0;
  place-items: center;
  border: 0;
  border-radius: 6px;
  background: transparent;
  color: #a8adba;
  cursor: pointer;
}

.slide-stage-toolbar button:hover:not(:disabled) {
  background: #32343c;
  color: #fff;
}

.slide-stage-toolbar button:disabled {
  opacity: 0.3;
}

.slide-stage-scroll {
  display: grid;
  min-height: 0;
  padding: 26px;
  overflow: auto;
  place-items: center;
  background: #141519;
}

.slide-canvas-card {
  display: flex;
  flex-direction: column;
  justify-content: center;
  gap: 0.55em;
  width: min(100%, 920px);
  padding: clamp(26px, 4.5vw, 64px);
  overflow: hidden;
  border: 1px solid #3b3d45;
  border-radius: 8px;
  background: #202229;
  box-shadow: 0 18px 48px rgb(0 0 0 / 36%);
  color: #eef1fa;
}

.slide-canvas-card.poster {
  width: min(100%, 760px);
  justify-content: flex-start;
}

.slide-element {
  position: relative;
  min-width: 0;
  padding: 3px;
  border: 1px solid transparent;
  border-radius: 5px;
  cursor: pointer;
  transition:
    border-color 120ms ease,
    background-color 120ms ease;
}

.slide-element:hover {
  border-color: #495a8e;
  background: rgb(93 119 190 / 8%);
}

.slide-element:focus-visible,
.slide-element.selected {
  border-color: #7f96dc;
  outline: none;
  background: rgb(93 119 190 / 15%);
  box-shadow: 0 0 0 2px rgb(93 119 190 / 14%);
}

.slide-element :deep(h1) {
  margin: 0;
  font-size: clamp(28px, 4vw, 48px);
  line-height: 1.15;
}

.slide-element :deep(h2) {
  margin: 0;
  font-size: clamp(22px, 3vw, 34px);
  line-height: 1.2;
}

.slide-element :deep(h3) {
  margin: 0;
  font-size: clamp(18px, 2.2vw, 25px);
}

.slide-element :deep(p),
.slide-element :deep(li),
.slide-element :deep(blockquote) {
  margin: 0;
  color: #d6dbe8;
  font-size: clamp(13px, 1.7vw, 19px);
  line-height: 1.55;
}

.slide-element :deep(ul),
.slide-element :deep(ol) {
  margin: 0;
  padding-left: 1.4em;
}

.slide-element :deep(pre) {
  margin: 0;
  padding: 11px;
  overflow: auto;
  border-radius: 6px;
  background: #121318;
  font-size: 12px;
}

.slide-element :deep(img) {
  display: block;
  max-width: 100%;
  max-height: 280px;
  margin: auto;
  object-fit: contain;
}

.slide-element :deep(table) {
  width: 100%;
  border-collapse: collapse;
  font-size: 12px;
}

.slide-element :deep(th),
.slide-element :deep(td) {
  padding: 5px 7px;
  border: 1px solid #4a4e5d;
  text-align: left;
}

.slide-empty {
  display: flex;
  align-items: center;
  justify-content: center;
  flex-direction: column;
  gap: 8px;
  color: #777;
  font-size: 12px;
}

@media (max-width: 760px) {
  .presentation-canvas {
    grid-template-columns: 132px minmax(0, 1fr);
  }

  .slide-stage-scroll {
    padding: 14px;
  }
}
</style>
