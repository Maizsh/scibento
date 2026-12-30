<script setup lang="ts">
import { onMounted, onBeforeUnmount, ref } from "vue";
import { invoke } from "@tauri-apps/api/core";
import type { Paper } from "@/composables/useWriting";
const props = defineProps<{ paper: Paper }>();
const sheet = ref<HTMLElement>(),
  src = ref("");
let stale = false,
  observer: IntersectionObserver | undefined;
async function render() {
  if (!props.paper.preview || !props.paper.external) return;
  try {
    const { loadPdfDocument } = await import(
      "@/features/paper-reader/pdfExtraction"
    );
    if (stale) return;
    const bytes = await invoke<number[]>("read_latex_preview", {
      projectId: props.paper.external,
    });
    if (stale) return;
    const task = loadPdfDocument(new Uint8Array(bytes));
    try {
      const page = await (await task.promise).getPage(1);
      const scale = 440 / page.getViewport({ scale: 1 }).width;
      const viewport = page.getViewport({ scale });
      const canvas = document.createElement("canvas");
      canvas.width = 440;
      canvas.height = Math.min(660, viewport.height);
      await page.render({
        canvas,
        viewport,
        canvasContext: canvas.getContext("2d")!,
      }).promise;
      if (!stale) src.value = canvas.toDataURL();
    } finally {
      await task.destroy();
    }
  } catch {
    /* A missing cached preview still has a title cover. */
  }
}
onMounted(() => {
  observer = new IntersectionObserver(([e]) => {
    if (e.isIntersecting) {
      observer?.disconnect();
      void render();
    }
  });
  observer.observe(sheet.value!);
});
onBeforeUnmount(() => {
  stale = true;
  observer?.disconnect();
});
</script>
<template>
  <div ref="sheet" class="sheet">
    <img v-if="src" :src="src" alt="" />
    <div v-else>
      <strong>{{ paper.title }}</strong
      ><span></span><i /><i /><i />
    </div>
  </div>
</template>
<style scoped>
.sheet {
  background: #fff;
  width: 65%;
  max-width: 225px;
  min-height: 310px;
  box-shadow: 0 2px 12px #253d4921;
  color: #232927;
  container-type: inline-size;
}
img {
  width: 100%;
  display: block;
}
.sheet > div {
  padding: 12% 10%;
  text-align: center;
}
strong {
  font:
    700 6cqw/1.35 "Songti SC",
    Georgia,
    serif;
  display: -webkit-box;
  -webkit-line-clamp: 3;
  -webkit-box-orient: vertical;
  overflow: hidden;
  overflow-wrap: anywhere;
}
span,
i {
  display: block;
  margin: 6cqw auto;
  background: #989e99;
  height: 1cqw;
  width: 35%;
}
i {
  width: 100%;
  height: 18cqw;
  background: repeating-linear-gradient(
    #afb4b3 0 0.6cqw,
    transparent 0.6cqw 3.2cqw
  );
  clip-path: polygon(0 0, 100% 0, 100% 80%, 60% 80%, 60% 100%, 0 100%);
}
</style>
