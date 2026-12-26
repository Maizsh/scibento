<script setup lang="ts">
import { computed } from "vue";
import { ChevronLeft, ChevronRight } from "lucide-vue-next";
import PptxSlideContent from "./PptxSlideContent.vue";
import type { PptxElement, PptxModel } from "./types";

const props = defineProps<{
  model: PptxModel;
  activeSlideIndex: number;
  selectedElement: {
    slideIndex: number;
    elementId: string;
  } | null;
  rootPath: string;
}>();

const emit = defineEmits<{
  "select-slide": [index: number];
  "select-element": [payload: {
    slideIndex: number;
    element: PptxElement;
  }];
}>();

const activeSlide = computed(
  () => props.model.slides[props.activeSlideIndex] ?? props.model.slides[0] ?? null,
);

function selectThumbnail(slideIndex: number) {
  emit("select-slide", slideIndex);
}
</script>

<template>
  <section class="pptx-canvas" aria-label="原生 PPTX 预览">
    <aside class="pptx-thumbnails" aria-label="PPTX 幻灯片列表">
      <div
        v-for="slide in model.slides"
        :key="slide.index"
        class="pptx-thumbnail"
        :class="{ active: slide.index === activeSlideIndex }"
        role="button"
        tabindex="0"
        :aria-label="`第 ${slide.number} 页`"
        :aria-current="slide.index === activeSlideIndex ? 'page' : undefined"
        @click="selectThumbnail(slide.index)"
        @keydown.enter.prevent="selectThumbnail(slide.index)"
        @keydown.space.prevent="selectThumbnail(slide.index)"
      >
        <span class="pptx-thumbnail-number">{{ slide.number }}</span>
        <span
          class="pptx-thumbnail-preview"
          :style="{ aspectRatio: String(model.aspectRatio) }"
        >
          <PptxSlideContent
            :slide="slide"
            :model="model"
            :root-path="rootPath"
            :interactive="false"
          />
        </span>
      </div>
    </aside>

    <div class="pptx-stage">
      <header v-if="activeSlide" class="pptx-stage-toolbar">
        <button
          type="button"
          aria-label="上一页"
          :disabled="activeSlideIndex <= 0"
          @click="emit('select-slide', activeSlideIndex - 1)"
        >
          <ChevronLeft :size="17" />
        </button>
        <span>{{ activeSlideIndex + 1 }} / {{ model.slides.length }}</span>
        <button
          type="button"
          aria-label="下一页"
          :disabled="activeSlideIndex >= model.slides.length - 1"
          @click="emit('select-slide', activeSlideIndex + 1)"
        >
          <ChevronRight :size="17" />
        </button>
      </header>

      <div v-if="activeSlide" class="pptx-stage-scroll">
        <div
          class="pptx-slide-frame"
          :style="{
            aspectRatio: String(model.aspectRatio),
            background: activeSlide.background,
          }"
        >
          <PptxSlideContent
            :slide="activeSlide"
            :model="model"
            :root-path="rootPath"
            :selected-element="selectedElement"
            @select-element="emit('select-element', $event)"
          />
        </div>
      </div>
    </div>
  </section>
</template>

<style scoped>
.pptx-canvas {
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

.pptx-thumbnails {
  min-height: 0;
  padding: 8px;
  overflow: auto;
  border-right: 1px solid #303030;
  background: #1d1d1d;
}

.pptx-thumbnail {
  display: grid;
  grid-template-columns: 20px minmax(0, 1fr);
  align-items: center;
  gap: 7px;
  width: 100%;
  margin-bottom: 8px;
  padding: 6px;
  border: 1px solid transparent;
  border-radius: 7px;
  background: #24252a;
  color: #aaa;
  cursor: pointer;
  outline: none;
}

.pptx-thumbnail:hover {
  background: #2c2e35;
}

.pptx-thumbnail:focus-visible,
.pptx-thumbnail.active {
  border-color: #5a70b3;
  background: #29344f;
  color: #f0f3ff;
}

.pptx-thumbnail-number {
  align-self: start;
  padding-top: 2px;
  color: #8790a7;
  font-size: 9px;
  text-align: center;
}

.pptx-thumbnail-preview {
  display: block;
  width: 100%;
  overflow: hidden;
  border: 1px solid #424752;
  border-radius: 2px;
  background: #fff;
  box-shadow: 0 4px 12px rgb(0 0 0 / 24%);
}

.pptx-stage {
  display: grid;
  grid-template-rows: 40px minmax(0, 1fr);
  min-width: 0;
  min-height: 0;
}

.pptx-stage-toolbar {
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 7px;
  border-bottom: 1px solid #2f3036;
  background: #202126;
  color: #9397a4;
  font-size: 10px;
}

.pptx-stage-toolbar button {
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

.pptx-stage-toolbar button:disabled {
  opacity: 0.3;
}

.pptx-stage-scroll {
  display: grid;
  min-height: 0;
  padding: 24px;
  overflow: auto;
  place-items: center;
  background: #141519;
}

.pptx-slide-frame {
  position: relative;
  width: min(100%, 1040px);
  overflow: hidden;
  border: 1px solid #3b3d45;
  border-radius: 4px;
  box-shadow: 0 18px 48px rgb(0 0 0 / 38%);
}

@media (max-width: 760px) {
  .pptx-canvas {
    grid-template-columns: 132px minmax(0, 1fr);
  }

  .pptx-stage-scroll {
    padding: 12px;
  }
}
</style>
