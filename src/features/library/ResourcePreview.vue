<script setup lang="ts">
import { invoke } from "@tauri-apps/api/core";
import { ref, watch } from "vue";
import { icons, readBytes, type Asset } from "@/composables/useResearch";
const props = defineProps<{
  asset: Pick<Asset, "id" | "path" | "modified" | "kind" | "size">;
  version?: string;
  detail?: boolean;
  thumbnail?: boolean;
}>();
const src = ref("");
const text = ref("");
watch(
  () => [props.asset.id, props.asset.modified, props.asset.path],
  async (_, __, clean) => {
    const a = props.asset;
    let url = "";
    let stale = false;
    src.value = text.value = "";
    clean(() => {
      stale = true;
      if (url) URL.revokeObjectURL(url);
    });
    if (a.size > (props.detail || props.thumbnail ? 32 : 5) * 1024 * 1024)
      return;
    const ext = a.path.split(".").pop()?.toLowerCase() ?? "";
    const image = ["jpg", "jpeg", "png", "webp", "gif", "svg"].includes(ext);
    const pdf = (props.detail || props.thumbnail) && ext === "pdf";
    if (
      !image &&
      !pdf &&
      !(
        props.detail &&
        /^(txt|md|bib|tex|csv|tsv|json|py|r|m|jl|js|ts|tsx|vue|jsx|css|c|cpp|rs|ipynb)$/.test(ext)
      )
    )
      return;
    try {
      const bytes = props.version
        ? await invoke<ArrayBuffer>("artifact_preview", {
            id: props.version,
            path: a.path,
          })
        : await readBytes(a as Asset);
      if (stale) return;
      if (image) {
        url = URL.createObjectURL(
          new Blob([bytes], {
            type:
              "image/" +
              (ext === "svg" ? "svg+xml" : ext === "jpg" ? "jpeg" : ext),
          }),
        );
        src.value = url;
      } else if (pdf) {
        const { loadPdfDocument } = await import(
          "@/features/paper-reader/pdfExtraction"
        );
        const task = loadPdfDocument(new Uint8Array(bytes));
        try {
          const page = await (await task.promise).getPage(1);
          const viewport = page.getViewport({
            scale:
              (props.thumbnail ? 96 : 580) /
              page.getViewport({ scale: 1 }).width,
          });
          const canvas = document.createElement("canvas");
          canvas.width = viewport.width;
          canvas.height = viewport.height;
          await page.render({
            canvas,
            viewport,
            canvasContext: canvas.getContext("2d")!,
          }).promise;
          if (!stale) src.value = canvas.toDataURL();
        } finally {
          await task.destroy();
        }
      } else text.value = new TextDecoder().decode(bytes.slice(0, 6000));
    } catch {
      if (!stale && props.detail)
        text.value = "无法预览，请尝试在原生应用中打开。";
    }
  },
  { immediate: true },
);
</script>
<template>
  <div class="preview">
    <img v-if="src" :src="src" alt="" @error="src = ''" />
    <pre v-else-if="text">{{ text }}</pre>
    <component :is="icons[asset.kind]" v-else :size="36" :stroke-width="1.3" />
  </div>
</template>
<style scoped>
.preview {
  height: 118px;
  display: grid;
  place-items: center;
  overflow: hidden;
  background: var(--surface);
  border-radius: 8px;
  color: var(--focus);
}
img {
  height: 100%;
  width: 100%;
  object-fit: contain;
  min-height: 0;
}
pre {
  margin: 0;
  max-height: 100%;
  width: 100%;
  padding: 10px;
  white-space: pre-wrap;
  overflow: auto;
  overflow-wrap: anywhere;
  font-size: 12px;
  color: var(--text);
}
</style>
