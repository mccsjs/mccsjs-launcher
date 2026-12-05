<script setup lang="ts">
import type { UnlistenFn } from "@tauri-apps/api/event";
import { listen } from "@tauri-apps/api/event";
import { onMounted, onUnmounted } from "vue";
import { useI18n } from "vue-i18n";
import { useTasksStore } from "@/stores/tasks";

const { t } = useI18n();
const store = useTasksStore();
const unlisteners: UnlistenFn[] = [];

onMounted(async () => {
  void store.init();
  unlisteners.push(
    await listen<{ id: string }>("task://done", (event) => {
      store.remove(event.payload.id);
    }),
  );
});

onUnmounted(() => {
  unlisteners.forEach((fn) => fn());
  unlisteners.length = 0;
  store.dispose();
});
</script>

<template>
  <div
    v-if="Object.keys(store.tasks).length > 0"
    class="fixed bottom-4 right-4 w-72 rounded-xl border border-line bg-panel p-3 text-sm shadow-lg"
  >
    <div class="mb-2 text-dim">{{ t("tasks.title") }}</div>
    <div v-for="(task, id) in store.tasks" :key="id" class="py-1">
      <div>{{ task.stage }}</div>
      <div class="text-xs text-dim">
        {{ (task.current / 1024 / 1024).toFixed(1) }} / {{ (task.total / 1024 / 1024).toFixed(1) }} MB
      </div>
    </div>
  </div>
</template>
