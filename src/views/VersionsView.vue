<script setup lang="ts">
import type { UnlistenFn } from "@tauri-apps/api/event";
import { listen } from "@tauri-apps/api/event";
import { onMounted, onUnmounted, ref } from "vue";
import { useI18n } from "vue-i18n";
import { call } from "@/api/invoke";

interface VersionSummary {
  id: string;
  versionType: string;
  installed: boolean;
}

const { t } = useI18n();
const installed = ref<VersionSummary[]>([]);
const remote = ref<VersionSummary[]>([]);
const error = ref<string | null>(null);
const loadingRemote = ref(false);
const installing = ref<Record<string, boolean>>({});
const launching = ref<string | null>(null);
const installTarget = ref<string | null>(null);
const loaderChoice = ref<"vanilla" | "fabric" | "quilt" | "forge" | "neoforge">("vanilla");
const loaderVersions = ref<string[]>([]);
const selectedLoader = ref("");
const loadingLoaders = ref(false);
const logVersion = ref<string | null>(null);
const logText = ref("");
const logLoading = ref(false);
const unlisteners: UnlistenFn[] = [];

async function refreshInstalled() {
  const result = await call<VersionSummary[]>("versions_installed");
  if (result.ok) installed.value = result.data;
}

async function refreshRemote() {
  loadingRemote.value = true;
  const result = await call<VersionSummary[]>("versions_remote");
  loadingRemote.value = false;
  if (result.ok) {
    remote.value = result.data.slice(0, 60);
    error.value = null;
  } else {
    error.value = result.error.message;
  }
}

function openInstall(id: string) {
  error.value = null;
  installTarget.value = id;
  loaderChoice.value = "vanilla";
  loaderVersions.value = [];
  selectedLoader.value = "";
}

async function onLoaderChange() {
  selectedLoader.value = "";
  loaderVersions.value = [];
  if (loaderChoice.value === "vanilla" || !installTarget.value) return;
  loadingLoaders.value = true;
  const result = await call<string[]>("loaders_versions", {
    kind: loaderChoice.value,
    gameVersion: installTarget.value,
  });
  loadingLoaders.value = false;
  if (result.ok) {
    loaderVersions.value = result.data;
    selectedLoader.value = result.data[0] ?? "";
  } else {
    error.value = result.error.message;
  }
}

async function confirmInstall() {
  const id = installTarget.value;
  if (!id) return;
  error.value = null;
  if (loaderChoice.value === "vanilla") {
    installTarget.value = null;
    installing.value = { ...installing.value, [id]: true };
    const result = await call("install_version", { versionId: id });
    if (!result.ok) {
      const next = { ...installing.value };
      delete next[id];
      installing.value = next;
      error.value = result.error.message;
    }
    return;
  }
  if (!selectedLoader.value) {
    error.value = t("versions.noLoaderVersion");
    return;
  }
  installing.value = { ...installing.value, [id]: true };
  const result = await call<string>("loader_install", {
    kind: loaderChoice.value,
    gameVersion: id,
    loaderVersion: selectedLoader.value,
  });
  if (result.ok) {
    installTarget.value = null;
  } else {
    const next = { ...installing.value };
    delete next[id];
    installing.value = next;
    error.value = result.error.message;
  }
}

async function launch(id: string) {
  error.value = null;
  launching.value = id;
  const result = await call<number>("launch_game", { versionId: id });
  launching.value = null;
  if (!result.ok) error.value = result.error.message;
}

async function openDir(id: string) {
  const result = await call("open_version_dir", { versionId: id });
  if (!result.ok) error.value = result.error.message;
}

async function removeVersion(id: string) {
  if (!window.confirm(t("versions.deleteConfirm"))) return;
  const result = await call("version_delete", { versionId: id });
  if (!result.ok) {
    error.value = result.error.message;
    return;
  }
  await refreshInstalled();
  void refreshRemote();
}

async function openLog(id: string) {
  logVersion.value = id;
  await refreshLog();
}

async function refreshLog() {
  if (!logVersion.value) return;
  logLoading.value = true;
  const result = await call<string>("game_log_tail", {
    versionId: logVersion.value,
    lines: 300,
  });
  logLoading.value = false;
  logText.value = result.ok ? result.data : result.error.message;
}

onMounted(async () => {
  await refreshInstalled();
  void refreshRemote();
  unlisteners.push(
    await listen<{ id: string; ok: boolean; message: string }>(
      "task://done",
      (event) => {
        const payload = event.payload;
        if (!payload.id.startsWith("install:")) return;
        const id = payload.id.slice("install:".length);
        if (!payload.ok) error.value = payload.message;
        if (installing.value[id]) {
          const next = { ...installing.value };
          delete next[id];
          installing.value = next;
        }
        void refreshInstalled();
        void refreshRemote();
      },
    ),
  );
});

onUnmounted(() => {
  unlisteners.forEach((fn) => fn());
  unlisteners.length = 0;
});
</script>

<template>
  <section class="space-y-6">
    <div class="flex items-center justify-between">
      <h1 class="text-xl font-semibold">{{ t("versions.title") }}</h1>
      <button class="rounded-lg bg-panel px-3 py-1.5 text-sm" @click="refreshRemote">
        {{ t("versions.refresh") }}
      </button>
    </div>
    <p v-if="error" class="text-sm text-red-400">{{ error }}</p>

    <div class="space-y-2">
      <div class="text-sm text-dim">{{ t("versions.installedSection") }}</div>
      <p v-if="installed.length === 0" class="text-sm text-dim">
        {{ t("versions.empty") }}
      </p>
      <div
        v-for="item in installed"
        :key="item.id"
        class="flex items-center justify-between gap-3 rounded-lg bg-panel px-3 py-2"
      >
        <div class="flex min-w-0 items-center gap-2">
          <span class="truncate font-medium">{{ item.id }}</span>
          <span class="rounded bg-bg px-2 py-0.5 text-xs text-dim">
            {{ item.versionType }}
          </span>
        </div>
        <div class="flex shrink-0 items-center gap-2">
          <button class="text-xs text-dim hover:text-fg" @click="openLog(item.id)">
            {{ t("versions.logs") }}
          </button>
          <button class="text-xs text-dim hover:text-fg" @click="openDir(item.id)">
            {{ t("versions.openDir") }}
          </button>
          <button class="text-xs text-dim hover:text-red-400" @click="removeVersion(item.id)">
            {{ t("versions.delete") }}
          </button>
          <button
            class="rounded-lg bg-accent px-3 py-1 text-xs text-white disabled:opacity-50"
            :disabled="launching !== null"
            @click="launch(item.id)"
          >
            {{ launching === item.id ? t("versions.launching") : t("versions.launch") }}
          </button>
        </div>
      </div>
    </div>

    <div class="space-y-2">
      <div class="text-sm text-dim">{{ t("versions.remoteSection") }}</div>
      <p v-if="loadingRemote" class="text-sm text-dim">{{ t("common.loading") }}</p>
      <div
        v-for="item in remote"
        :key="item.id"
        class="flex items-center justify-between rounded-lg border border-line px-3 py-2"
      >
        <div class="flex items-center gap-2">
          <span>{{ item.id }}</span>
          <span class="rounded bg-panel px-2 py-0.5 text-xs text-dim">
            {{ item.versionType }}
          </span>
        </div>
        <span v-if="item.installed" class="text-xs text-dim">
          {{ t("versions.installed") }}
        </span>
        <button
          v-else
          class="rounded-lg bg-panel px-3 py-1 text-xs disabled:opacity-50"
          :disabled="!!installing[item.id]"
          @click="openInstall(item.id)"
        >
          {{ installing[item.id] ? t("common.loading") : t("versions.install") }}
        </button>
      </div>
    </div>

    <div
      v-if="installTarget"
      class="fixed inset-0 z-50 flex items-center justify-center bg-black/60 p-8"
      @click.self="installTarget = null"
    >
      <div class="w-full max-w-md space-y-4 rounded-xl border border-line bg-panel p-5">
        <div class="font-medium">
          {{ t("versions.installTitle") }}: {{ installTarget }}
        </div>
        <label class="block space-y-1 text-sm">
          <span class="text-dim">{{ t("versions.installLoader") }}</span>
          <select
            v-model="loaderChoice"
            class="w-full rounded-lg border border-line bg-bg px-3 py-1.5 outline-none"
            @change="onLoaderChange"
          >
            <option value="vanilla">{{ t("versions.vanillaLoader") }}</option>
            <option value="fabric">Fabric</option>
            <option value="quilt">Quilt</option>
            <option value="forge">Forge</option>
            <option value="neoforge">NeoForge</option>
          </select>
        </label>
        <label v-if="loaderChoice !== 'vanilla'" class="block space-y-1 text-sm">
          <span class="text-dim">{{ t("versions.loaderVersion") }}</span>
          <select
            v-model="selectedLoader"
            class="w-full rounded-lg border border-line bg-bg px-3 py-1.5 outline-none"
            :disabled="loadingLoaders"
          >
            <option v-if="loadingLoaders" value="">
              {{ t("versions.loadingLoaders") }}
            </option>
            <option v-for="version in loaderVersions" :key="version" :value="version">
              {{ version }}
            </option>
          </select>
        </label>
        <div class="flex justify-end gap-3 text-sm">
          <button class="text-dim hover:text-fg" @click="installTarget = null">
            {{ t("versions.cancel") }}
          </button>
          <button
            class="rounded-lg bg-accent px-4 py-1.5 text-white"
            @click="confirmInstall"
          >
            {{ t("versions.confirmInstall") }}
          </button>
        </div>
      </div>
    </div>

    <div
      v-if="logVersion"
      class="fixed inset-0 z-50 flex items-center justify-center bg-black/60 p-8"
      @click.self="logVersion = null"
    >
      <div class="flex max-h-full w-full max-w-4xl flex-col rounded-xl border border-line bg-panel">
        <div class="flex items-center justify-between border-b border-line px-4 py-2 text-sm">
          <span>{{ t("versions.logTitle") }}: {{ logVersion }}</span>
          <div class="flex gap-3">
            <button class="text-dim hover:text-fg" @click="refreshLog">
              {{ logLoading ? t("common.loading") : t("versions.logRefresh") }}
            </button>
            <button class="text-dim hover:text-fg" @click="logVersion = null">
              {{ t("versions.logClose") }}
            </button>
          </div>
        </div>
        <pre class="flex-1 overflow-auto whitespace-pre-wrap p-4 text-xs">{{ logText }}</pre>
      </div>
    </div>
  </section>
</template>
