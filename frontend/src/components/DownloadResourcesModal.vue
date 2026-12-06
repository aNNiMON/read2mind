<script setup lang="ts">
import { onMounted, onUnmounted, ref } from "vue";
import type { ExternalResource, Item } from "../api/Item";
import ItemsApi from "../api/ItemsApi";
import IconFile from "~icons/lucide/file";
import IconImage from "~icons/lucide/image";
import IconX from "~icons/lucide/x";

const itemsApi = new ItemsApi();

const props = defineProps<{
  item: Item;
}>();

const emit = defineEmits<{ close: [] }>();

const loading = ref(true);
const error = ref<string | null>(null);
const resources = ref<ExternalResource[]>([]);
const selectedUrls = ref<string[]>([]);

const onKeydown = (event: KeyboardEvent) => {
  if (event.key === "Escape") emit("close");
};

onMounted(async () => {
  window.addEventListener("keydown", onKeydown);
  const response = await itemsApi.getExternalResources(props.item.path);
  loading.value = false;
  if (response.ok) {
    resources.value = response.resources;
  } else {
    error.value = response.error;
  }
});

onUnmounted(() => {
  window.removeEventListener("keydown", onKeydown);
});
</script>

<template>
  <div class="res-backdrop" @click.self="emit('close')">
    <div
      class="res-modal"
      role="dialog"
      aria-modal="true"
      aria-label="Download resources"
    >
      <header class="res-head">
        <h2 class="res-title">Download resources</h2>
        <button class="res-close" type="button" title="Close" @click="emit('close')">
          <IconX />
        </button>
      </header>

      <p v-if="loading" class="res-status">Scanning content.md…</p>
      <p v-else-if="error" class="res-error">{{ error }}</p>
      <p v-else-if="!resources.length" class="res-empty">
        No external resources found in content.md.
      </p>

      <ul v-else class="res-list">
        <li v-for="res in resources" :key="res.url" class="res-row" :title="res.url">
          <label class="res-label">
            <input
              v-model="selectedUrls"
              type="checkbox"
              class="res-checkbox"
              :value="res.url"
            />
            <span class="res-kind" :title="res.kind">
              <IconImage v-if="res.kind === 'image'" />
              <IconFile v-else />
            </span>
            <span class="res-info">
              <span class="res-name">{{ res.suggested_filename }}</span>
              <span class="res-url">{{ res.url }}</span>
            </span>
          </label>
        </li>
      </ul>
    </div>
  </div>
</template>

<style scoped>
.res-backdrop {
  position: fixed;
  inset: 0;
  z-index: 100;
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 1rem;
  background: color-mix(in srgb, #000 45%, transparent);
}
.res-modal {
  display: flex;
  flex-direction: column;
  width: min(34rem, 100%);
  max-height: min(75vh, 38rem);
  box-sizing: border-box;
  padding: 1.25rem;
  border: 1px solid var(--border);
  border-radius: 0.75rem;
  background: var(--bg);
  box-shadow: var(--shadow);
}
.res-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 0.5rem;
  margin-bottom: 0.75rem;
}
.res-title {
  font-size: 1.1rem;
  margin: 0;
}
.res-close {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 1.875rem;
  height: 1.875rem;
  border: 1px solid var(--border);
  border-radius: 0.375rem;
  background: var(--bg);
  color: var(--text);
  cursor: pointer;
}
.res-close:hover {
  border-color: var(--accent-border);
  color: var(--accent);
}
.res-status,
.res-empty {
  font-size: 0.875rem;
  color: var(--text);
  opacity: 0.75;
  margin: 0.5rem 0 0;
}
.res-error {
  font-size: 0.8125rem;
  color: var(--danger);
  margin: 0 0 0.5rem;
}
.res-list {
  list-style: none;
  margin: 0;
  padding: 0;
  overflow-y: auto;
  min-height: 0;
}
.res-row {
  border-bottom: 1px solid var(--border);
}
.res-label {
  display: flex;
  align-items: center;
  gap: 0.625rem;
  padding: 0.5rem 0.25rem;
  cursor: pointer;
}
.res-label:hover {
  background: var(--accent-bg);
}
.res-checkbox {
  flex: 0 0 auto;
  margin: 0;
  cursor: pointer;
}
.res-kind {
  flex: 0 0 auto;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  color: var(--text);
  opacity: 0.8;
}
.res-info {
  display: flex;
  flex-direction: column;
  min-width: 0;
  flex: 1;
}
.res-name {
  font-size: 0.875rem;
  color: var(--text-h);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.res-url {
  font-size: 0.75rem;
  color: var(--text);
  opacity: 0.7;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
</style>
