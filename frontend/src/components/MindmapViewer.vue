<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref, watch } from "vue";
import { parse } from "@markmap/parse";
import { Markmap, resolveViewOptions } from "@markmap/view";

const props = defineProps<{ markdown: string }>();

const svgRef = ref<SVGSVGElement>();
let mm: Markmap | null = null;

const { options: markmapOptions } = resolveViewOptions(
  {},
  { wrapWidth: 400, colorDepth: 3 },
);

function update(md: string) {
  if (!mm) return;
  const { root } = parse(md);
  mm.setTree(root);
  mm.fit();
}

onMounted(() => {
  if (!svgRef.value) return;
  const { root } = parse(props.markdown);
  mm = Markmap.create(svgRef.value, root, markmapOptions);
});

watch(() => props.markdown, update);

onBeforeUnmount(() => {
  mm?.destroy();
  mm = null;
});

defineExpose({
  collapseAll: () => mm?.foldAll(),
  expandAll: () => mm?.expandAll(),
  fit: () => mm?.fit(),
});
</script>

<template>
  <div class="mindmap-wrap">
    <svg ref="svgRef" class="mindmap-svg"></svg>
  </div>
</template>

<style scoped>
.mindmap-wrap {
  flex: 1;
  min-height: 0;
  display: flex;
}
.mindmap-svg {
  flex: 1;
  width: 100%;
  height: 100%;
  display: block;
}
/* markmap hardcodes light-mode colors via these vars on the `.markmap` svg;
   map them to the app theme so the mindmap follows light/dark automatically. */
.mindmap-wrap :deep(.markmap) {
  --mm-text: var(--text-h);
  --mm-bg: var(--bg);
  --mm-link: var(--accent);
  --mm-code-bg: var(--code-bg);
  --mm-code-text: var(--text-h);
  --mm-toggle-bg: var(--bg);
}
</style>
