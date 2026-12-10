<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from "vue";
import type {
  DownloadedResource,
  DownloadResourcesJob,
  ExternalResource,
  Item,
} from "../api/Item";
import ItemsApi from "../api/ItemsApi";
import IconFile from "~icons/lucide/file";
import IconImage from "~icons/lucide/image";
import IconX from "~icons/lucide/x";

const itemsApi = new ItemsApi();

const props = defineProps<{
  item: Item;
}>();

const emit = defineEmits<{
  close: [];
  completed: [downloaded: DownloadedResource[]];
}>();

const loading = ref(true);
const error = ref<string | null>(null);
const resources = ref<ExternalResource[]>([]);
const selectedUrls = ref<string[]>([]);
const downloading = ref(false);
const job = ref<DownloadResourcesJob | null>(null);

let pollController: AbortController | null = null;
let isUnmounted = false;

const allSelected = computed(
  () => resources.value.length > 0 && selectedUrls.value.length === resources.value.length,
);

const summaryText = computed(() => {
  const current = job.value;
  if (!current || downloading.value) return "";
  const count = current.downloaded.length;
  if (count > 0) {
    return `Downloaded ${count} ${count === 1 ? "resource" : "resources"}.`;
  }
  if (current.status === "failed" || current.errors.length > 0) {
    return "Failed to download selected resources.";
  }
  return "No resources downloaded.";
});

const selectAll = () => {
  if (downloading.value) return;
  selectedUrls.value = resources.value.map((res) => res.url);
};

const deselectAll = () => {
  if (downloading.value) return;
  selectedUrls.value = [];
};

const abortPolling = () => {
  pollController?.abort();
  pollController = null;
};

const closeModal = () => {
  abortPolling();
  emit("close");
};

const reloadResources = async () => {
  const response = await itemsApi.getExternalResources(props.item.path);
  if (isUnmounted) return;

  if (response.ok) {
    resources.value = response.resources;
    const availableUrls = new Set(response.resources.map((resource) => resource.url));
    selectedUrls.value = selectedUrls.value.filter((url) => availableUrls.has(url));
  } else {
    error.value = response.error;
  }
};

const startDownload = async () => {
  if (downloading.value || selectedUrls.value.length === 0) return;

  abortPolling();
  downloading.value = true;
  error.value = null;
  job.value = null;

  const controller = new AbortController();
  pollController = controller;

  const startResp = await itemsApi.downloadResources(
    props.item.path,
    selectedUrls.value,
  );
  if (isUnmounted || controller.signal.aborted) return;

  if (!startResp.ok) {
    downloading.value = false;
    if (pollController === controller) pollController = null;
    error.value = startResp.error;
    return;
  }

  let currentJob = startResp.job;
  job.value = currentJob;

  try {
    while (currentJob.status === "in_progress") {
      if (isUnmounted || controller.signal.aborted) return;

      const statusResp = await itemsApi.getDownloadResourcesStatus(
        props.item.path,
        { wait: true, signal: controller.signal },
      );
      if (isUnmounted || controller.signal.aborted) return;

      if (!statusResp.ok) {
        downloading.value = false;
        error.value = statusResp.error;
        return;
      }

      currentJob = statusResp.job;
      job.value = currentJob;
    }

    downloading.value = false;
    if (currentJob.downloaded.length > 0) {
      const downloadedSet = new Set(currentJob.downloaded.map((entry) => entry.url));
      selectedUrls.value = selectedUrls.value.filter((url) => !downloadedSet.has(url));
      await reloadResources();
      emit("completed", currentJob.downloaded);
    }
  } finally {
    if (pollController === controller) {
      pollController = null;
    }
  }
};

const onKeydown = (event: KeyboardEvent) => {
  if (event.key === "Escape") closeModal();
};

onMounted(async () => {
  window.addEventListener("keydown", onKeydown);
  await reloadResources();
  if (isUnmounted) return;
  loading.value = false;
});

onUnmounted(() => {
  isUnmounted = true;
  abortPolling();
  window.removeEventListener("keydown", onKeydown);
});
</script>

<template>
  <div class="res-backdrop" @click.self="closeModal">
    <div
      class="res-modal"
      role="dialog"
      aria-modal="true"
      aria-label="Download resources"
    >
      <header class="res-head">
        <h2 class="res-title">Download resources</h2>
        <button class="res-close" type="button" title="Close" @click="closeModal">
          <IconX />
        </button>
      </header>

      <p v-if="loading" class="res-status">Scanning content.md…</p>
      <p v-else-if="error && !resources.length" class="res-error">{{ error }}</p>
      <p v-else-if="!resources.length" class="res-empty">
        No external resources found in content.md.
      </p>

      <template v-else>
        <div class="res-toolbar">
          <div class="res-select-actions">
            <button
              type="button"
              class="res-select-btn"
              :disabled="downloading || allSelected"
              @click="selectAll"
            >
              Select all
            </button>
            <button
              type="button"
              class="res-select-btn"
              :disabled="downloading || selectedUrls.length === 0"
              @click="deselectAll"
            >
              Deselect all
            </button>
          </div>
          <span class="res-count">
            {{ selectedUrls.length }} / {{ resources.length }} selected
          </span>
        </div>

        <ul class="res-list">
          <li v-for="res in resources" :key="res.url" class="res-row" :title="res.url">
            <label class="res-label" :class="{ disabled: downloading }">
              <input
                v-model="selectedUrls"
                type="checkbox"
                class="res-checkbox"
                :value="res.url"
                :disabled="downloading"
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

        <p v-if="error" class="res-error res-error-inline">{{ error }}</p>

        <ul v-if="job && !downloading && job.errors.length" class="res-errors">
          <li v-for="err in job.errors" :key="err.url" class="res-error-item">
            <span class="res-error-url">{{ err.url }}</span>: {{ err.error }}
          </li>
        </ul>

        <footer class="res-footer">
          <span v-if="downloading" class="res-progress">
            {{ job ? `Downloading… ${job.completed} / ${job.total}` : "Starting download…" }}
          </span>
          <span
            v-else-if="summaryText"
            class="res-summary"
            :class="{ 'is-error': job?.status === 'failed' }"
          >
            {{ summaryText }}
          </span>
          <button
            type="button"
            class="res-download-btn"
            :disabled="downloading || selectedUrls.length === 0"
            @click="startDownload"
          >
            {{ downloading ? "Downloading…" : "Download" }}
          </button>
        </footer>
      </template>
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
.res-toolbar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 0.75rem;
  padding-bottom: 0.625rem;
  border-bottom: 1px solid var(--border);
}
.res-select-actions {
  display: flex;
  align-items: center;
  gap: 0.5rem;
}
.res-select-btn {
  font: inherit;
  font-size: 0.75rem;
  padding: 0.25rem 0.625rem;
  border: 1px solid var(--border);
  border-radius: 0.375rem;
  background: var(--bg);
  color: var(--text);
  cursor: pointer;
}
.res-select-btn:hover:not(:disabled) {
  border-color: var(--accent-border);
  color: var(--accent);
}
.res-select-btn:disabled {
  opacity: 0.45;
  cursor: not-allowed;
}
.res-count {
  font-size: 0.8125rem;
  color: var(--text);
  opacity: 0.8;
  font-variant-numeric: tabular-nums;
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
.res-label.disabled {
  opacity: 0.65;
  cursor: not-allowed;
}
.res-label.disabled:hover {
  background: transparent;
}
.res-checkbox {
  flex: 0 0 auto;
  margin: 0;
  cursor: pointer;
}
.res-checkbox:disabled {
  cursor: not-allowed;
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
.res-error-inline {
  margin: 0.625rem 0 0;
}
.res-errors {
  list-style: none;
  margin: 0.625rem 0 0;
  padding: 0.5rem 0.625rem;
  max-height: 6rem;
  overflow-y: auto;
  border: 1px solid var(--border);
  border-radius: 0.375rem;
  background: color-mix(in srgb, var(--danger) 8%, transparent);
  font-size: 0.75rem;
  color: var(--danger);
}
.res-error-item + .res-error-item {
  margin-top: 0.25rem;
}
.res-error-url {
  word-break: break-all;
  font-weight: 600;
}
.res-footer {
  display: flex;
  align-items: center;
  justify-content: flex-end;
  gap: 0.75rem;
  margin-top: 0.875rem;
  padding-top: 0.75rem;
  border-top: 1px solid var(--border);
}
.res-progress,
.res-summary {
  margin-right: auto;
  font-size: 0.8125rem;
  color: var(--text);
  font-variant-numeric: tabular-nums;
}
.res-summary.is-error {
  color: var(--danger);
}
.res-download-btn {
  font: inherit;
  font-size: 0.875rem;
  font-weight: 500;
  padding: 0.45em 1.1em;
  border: none;
  border-radius: 0.375rem;
  background: var(--accent);
  color: var(--bg);
  cursor: pointer;
}
.res-download-btn:disabled {
  opacity: 0.5;
  cursor: not-allowed;
}
</style>
