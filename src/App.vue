<script setup lang="ts">
import { onMounted } from "vue";
import { useI18n } from "vue-i18n";
import TaskDrawer from "@/components/TaskDrawer.vue";
import { i18n } from "@/i18n";
import { useSettingsStore } from "@/stores/settings";

const { t } = useI18n();
const settingsStore = useSettingsStore();

const nav = [
  { to: "/", key: "home" },
  { to: "/versions", key: "versions" },
  { to: "/mods", key: "mods" },
  { to: "/settings", key: "settings" },
  { to: "/login", key: "login" },
];

onMounted(async () => {
  await settingsStore.load();
  const language = settingsStore.settings?.language;
  if (language) i18n.global.locale.value = language as "zh-CN" | "en";
});
</script>

<template>
  <div class="flex h-screen">
    <aside class="flex w-44 shrink-0 flex-col border-r border-line">
      <div class="px-4 py-5 text-lg font-bold">{{ t("app.name") }}</div>
      <nav class="flex flex-col gap-1 px-2">
        <RouterLink v-for="item in nav" :key="item.to" :to="item.to" class="nav-link">
          {{ t(`nav.${item.key}`) }}
        </RouterLink>
      </nav>
      <div class="mt-auto px-4 py-3 text-xs text-dim">v0.1.0</div>
    </aside>
    <main class="flex-1 overflow-auto p-6">
      <RouterView />
    </main>
    <TaskDrawer />
  </div>
</template>
