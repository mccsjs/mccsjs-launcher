import { defineStore } from "pinia";
import { ref } from "vue";
import { call } from "@/api/invoke";

export interface Settings {
  language: string;
  downloadConcurrency: number;
  memoryMb: number;
  mirror: string;
}

export const useSettingsStore = defineStore("settings", () => {
  const settings = ref<Settings | null>(null);
  const error = ref<string | null>(null);

  async function load() {
    const result = await call<Settings>("settings_get");
    if (result.ok) {
      settings.value = result.data;
      error.value = null;
    } else {
      error.value = result.error.message;
    }
  }

  return { settings, error, load };
});
