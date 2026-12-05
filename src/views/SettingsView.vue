<script setup lang="ts">
import { check } from "@tauri-apps/plugin-updater";
import { onMounted, ref } from "vue";
import { useI18n } from "vue-i18n";
import { call } from "@/api/invoke";
import { i18n } from "@/i18n";

interface Settings {
  language: string;
  downloadConcurrency: number;
  memoryMb: number;
  mirror: string;
}

interface PathsInfo {
  gameDir: string;
  dataDir: string;
}

const { t } = useI18n();
const settings = ref<Settings | null>(null);
const paths = ref<PathsInfo | null>(null);
const error = ref<string | null>(null);
const saved = ref(false);
const updateStatus = ref("");
const checking = ref(false);

onMounted(async () => {
  const result = await call<Settings>("settings_get");
  if (result.ok) settings.value = result.data;
  else error.value = result.error.message;
  const info = await call<PathsInfo>("paths_info");
  if (info.ok) paths.value = info.data;
});

async function save() {
  if (!settings.value) return;
  saved.value = false;
  error.value = null;
  const result = await call("settings_set", { settings: settings.value });
  if (result.ok) {
    saved.value = true;
    i18n.global.locale.value = settings.value.language as "zh-CN" | "en";
  } else {
    error.value = result.error.message;
  }
}

async function openGameDir() {
  await call("open_game_dir");
}

async function checkUpdate() {
  checking.value = true;
  updateStatus.value = "";
  try {
    const update = await check();
    updateStatus.value = update
      ? `${t("settings.updateAvailable")} ${update.version}`
      : t("settings.upToDate");
  } catch {
    updateStatus.value = t("settings.updateFailed");
  } finally {
    checking.value = false;
  }
}
</script>

<template>
  <section class="space-y-5">
    <h1 class="text-xl font-semibold">{{ t("settings.title") }}</h1>
    <p v-if="error" class="text-sm text-red-400">{{ error }}</p>
    <p v-if="saved" class="text-sm text-green-400">{{ t("settings.saved") }}</p>

    <div v-if="settings" class="grid max-w-2xl grid-cols-2 gap-4">
      <div class="space-y-3 rounded-xl border border-line bg-panel p-4">
        <div class="font-medium">{{ t("settings.general") }}</div>
        <label class="block space-y-1 text-sm">
          <span class="text-dim">{{ t("settings.language") }}</span>
          <select
            v-model="settings.language"
            class="w-full rounded-lg border border-line bg-bg px-3 py-1.5 outline-none"
          >
            <option value="zh-CN">简体中文</option>
            <option value="en">English</option>
          </select>
        </label>
        <label class="block space-y-1 text-sm">
          <span class="text-dim">{{ t("settings.memory") }}</span>
          <input
            v-model.number="settings.memoryMb"
            type="number"
            min="1024"
            max="32768"
            step="512"
            class="w-full rounded-lg border border-line bg-bg px-3 py-1.5 outline-none"
          />
        </label>
      </div>

      <div class="space-y-3 rounded-xl border border-line bg-panel p-4">
        <div class="font-medium">{{ t("settings.download") }}</div>
        <label class="block space-y-1 text-sm">
          <span class="text-dim">{{ t("settings.concurrency") }}</span>
          <input
            v-model.number="settings.downloadConcurrency"
            type="number"
            min="1"
            max="64"
            class="w-full rounded-lg border border-line bg-bg px-3 py-1.5 outline-none"
          />
        </label>
        <label class="block space-y-1 text-sm">
          <span class="text-dim">{{ t("settings.mirror") }}</span>
          <select
            v-model="settings.mirror"
            class="w-full rounded-lg border border-line bg-bg px-3 py-1.5 outline-none"
          >
            <option value="auto">{{ t("settings.mirrorAuto") }}</option>
            <option value="official">{{ t("settings.mirrorOfficial") }}</option>
            <option value="mirror">{{ t("settings.mirrorPreferred") }}</option>
          </select>
        </label>
      </div>

      <div class="col-span-2 space-y-2 rounded-xl border border-line bg-panel p-4 text-sm">
        <div class="font-medium">{{ t("settings.paths") }}</div>
        <div class="flex items-center justify-between gap-3">
          <span class="text-dim">{{ t("settings.gameDir") }}</span>
          <span class="truncate text-xs">{{ paths?.gameDir }}</span>
        </div>
        <div class="flex items-center justify-between gap-3">
          <span class="text-dim">{{ t("settings.dataDir") }}</span>
          <span class="truncate text-xs">{{ paths?.dataDir }}</span>
        </div>
        <button class="rounded-lg bg-bg px-3 py-1.5 text-sm" @click="openGameDir">
          {{ t("settings.open") }}
        </button>
      </div>

      <div class="col-span-2 space-y-2 rounded-xl border border-line bg-panel p-4 text-sm">
        <div class="font-medium">{{ t("settings.update") }}</div>
        <div class="flex items-center gap-3">
          <button
            class="rounded-lg bg-bg px-3 py-1.5 disabled:opacity-50"
            :disabled="checking"
            @click="checkUpdate"
          >
            {{ checking ? t("settings.checking") : t("settings.checkUpdate") }}
          </button>
          <span v-if="updateStatus" class="text-xs text-dim">{{ updateStatus }}</span>
        </div>
      </div>
    </div>

    <button
      v-if="settings"
      class="rounded-lg bg-accent px-4 py-1.5 text-sm text-white"
      @click="save"
    >
      {{ t("settings.save") }}
    </button>
  </section>
</template>
