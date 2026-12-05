import type { UnlistenFn } from "@tauri-apps/api/event";
import { onUnmounted } from "vue";

export function useListeners() {
  const unlisteners: UnlistenFn[] = [];

  function track(unlisten: UnlistenFn) {
    unlisteners.push(unlisten);
  }

  onUnmounted(() => {
    unlisteners.forEach((fn) => fn());
    unlisteners.length = 0;
  });

  return { track };
}
