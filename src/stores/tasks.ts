import type { UnlistenFn } from "@tauri-apps/api/event";
import { listen } from "@tauri-apps/api/event";
import { defineStore } from "pinia";
import { ref } from "vue";

export interface TaskProgress {
  id: string;
  stage: string;
  current: number;
  total: number;
}

export const useTasksStore = defineStore("tasks", () => {
  const tasks = ref<Record<string, TaskProgress>>({});
  let unlisten: UnlistenFn | null = null;

  async function init() {
    if (unlisten) return;
    unlisten = await listen<TaskProgress>("task://progress", (event) => {
      tasks.value = { ...tasks.value, [event.payload.id]: event.payload };
    });
  }

  function remove(id: string) {
    if (!(id in tasks.value)) return;
    const next = { ...tasks.value };
    delete next[id];
    tasks.value = next;
  }

  function dispose() {
    unlisten?.();
    unlisten = null;
  }

  return { tasks, init, remove, dispose };
});
