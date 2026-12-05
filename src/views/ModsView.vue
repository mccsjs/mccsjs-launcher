<script setup lang="ts">
import { computed, onMounted, ref } from "vue";
import { useI18n } from "vue-i18n";
import { call } from "@/api/invoke";

interface VersionSummary {
  id: string;
  versionType: string;
  installed: boolean;
}

interface InstanceInfo {
  versionId: string;
  gameVersion: string;
  loader: string;
}

interface LocalMod {
  fileName: string;
  size: number;
  enabled: boolean;
}

interface ModHit {
  projectId: string;
  slug: string;
  title: string;
  description: string;
  downloads: number;
  iconUrl: string | null;
}

const { t } = useI18n();
const instances = ref<string[]>([]);
const selected = ref("");
const info = ref<InstanceInfo | null>(null);
const mods = ref<LocalMod[]>([]);
const query = ref("");
const searchResults = ref<ModHit[]>([]);
const searching = ref(false);
const error = ref<string | null>(null);
const notice = ref<string | null>(null);

const moddable = computed(() => !!info.value && info.value.loader !== "vanilla");

async function loadInstances() {
  const result = await call<VersionSummary[]>("versions_installed");
  if (!result.ok) {
    error.value = result.error.message;
    return;
  }
  instances.value = result.data.map((version) => version.id);
  if (!selected.value && instances.value.length > 0) {
    selected.value = instances.value[0];
    await selectInstance();
  }
}

async function selectInstance() {
  error.value = null;
  notice.value = null;
  searchResults.value = [];
  if (!selected.value) return;
  const meta = await call<InstanceInfo>("instance_info", {
    versionId: selected.value,
  });
  if (!meta.ok) {
    error.value = meta.error.message;
    info.value = null;
    mods.value = [];
    return;
  }
  info.value = meta.data;
  await refreshMods();
}

async function refreshMods() {
  if (!selected.value) return;
  const result = await call<LocalMod[]>("mods_list", {
    versionId: selected.value,
  });
  if (result.ok) mods.value = result.data;
  else error.value = result.error.message;
}

async function toggle(mod: LocalMod) {
  const result = await call("mods_set_enabled", {
    versionId: selected.value,
    fileName: mod.fileName,
    enabled: !mod.enabled,
  });
  if (!result.ok) error.value = result.error.message;
  await refreshMods();
}

async function removeMod(mod: LocalMod) {
  if (!window.confirm(t("mods.deleteConfirm", { name: mod.fileName }))) return;
  const result = await call("mods_delete", {
    versionId: selected.value,
    fileName: mod.fileName,
  });
  if (!result.ok) error.value = result.error.message;
  await refreshMods();
}

async function openModsDir() {
  await call("mods_open_dir", { versionId: selected.value });
}

async function search() {
  if (!info.value || !moddable.value) return;
  searching.value = true;
  error.value = null;
  notice.value = null;
  const result = await call<ModHit[]>("modrinth_search", {
    query: query.value,
    gameVersion: info.value.gameVersion,
    loader: info.value.loader,
  });
  searching.value = false;
  if (result.ok) searchResults.value = result.data;
  else error.value = result.error.message;
}

async function installHit(hit: ModHit) {
  if (!info.value) return;
  error.value = null;
  notice.value = null;
  const result = await call<number>("modrinth_install", {
    versionId: selected.value,
    projectId: hit.projectId,
    gameVersion: info.value.gameVersion,
    loader: info.value.loader,
  });
  if (result.ok) {
    notice.value = t("mods.installed", { count: result.data });
    await refreshMods();
  } else {
    error.value = result.error.message;
  }
}

onMounted(loadInstances);
</script>

<template>
  <section class="space-y-5">
    <h1 class="text-xl font-semibold">{{ t("mods.title") }}</h1>
    <p v-if="error" class="text-sm text-red-400">{{ error }}</p>
    <p v-if="notice" class="text-sm text-green-400">{{ notice }}</p>

    <div class="flex items-center gap-3 text-sm">
      <span class="text-dim">{{ t("mods.instance") }}</span>
      <select
        v-model="selected"
        class="rounded-lg border border-line bg-panel px-3 py-1.5 outline-none"
        @change="selectInstance"
      >
        <option v-for="id in instances" :key="id" :value="id">{{ id }}</option>
      </select>
      <span v-if="info" class="text-xs text-dim">
        {{ t("mods.gameVersion") }} {{ info.gameVersion }} · {{ info.loader }}
      </span>
    </div>

    <p v-if="info && !moddable" class="text-sm text-yellow-500">
      {{ t("mods.vanillaHint") }}
    </p>

    <div v-if="moddable" class="space-y-2">
      <div class="flex items-center justify-between">
        <div class="text-sm text-dim">{{ t("mods.local") }}</div>
        <div class="flex gap-3 text-xs">
          <button class="text-dim hover:text-fg" @click="openModsDir">
            {{ t("mods.openDir") }}
          </button>
          <button class="text-dim hover:text-fg" @click="refreshMods">
            {{ t("mods.refresh") }}
          </button>
        </div>
      </div>
      <p v-if="mods.length === 0" class="text-sm text-dim">{{ t("mods.empty") }}</p>
      <div
        v-for="mod in mods"
        :key="mod.fileName"
        class="flex items-center justify-between gap-3 rounded-lg bg-panel px-3 py-2 text-sm"
      >
        <span class="min-w-0 flex-1 truncate" :class="{ 'text-dim': !mod.enabled }">
          {{ mod.fileName }}
        </span>
        <span class="text-xs text-dim">{{ (mod.size / 1024 / 1024).toFixed(2) }} MB</span>
        <button class="text-xs text-dim hover:text-fg" @click="toggle(mod)">
          {{ mod.enabled ? t("mods.disable") : t("mods.enable") }}
        </button>
        <button class="text-xs text-dim hover:text-red-400" @click="removeMod(mod)">
          {{ t("mods.delete") }}
        </button>
      </div>
    </div>

    <div v-if="moddable" class="space-y-2">
      <div class="flex items-center gap-2">
        <input
          v-model="query"
          class="w-72 rounded-lg border border-line bg-panel px-3 py-1.5 text-sm outline-none focus:border-accent"
          :placeholder="t('mods.searchPlaceholder')"
          @keyup.enter="search"
        />
        <button
          class="rounded-lg bg-accent px-3 py-1.5 text-sm text-white disabled:opacity-50"
          :disabled="searching"
          @click="search"
        >
          {{ searching ? t("mods.searching") : t("mods.search") }}
        </button>
      </div>
      <p v-if="searchResults.length === 0" class="text-xs text-dim">
        {{ t("mods.noResults") }}
      </p>
      <div
        v-for="hit in searchResults"
        :key="hit.projectId"
        class="flex items-center gap-3 rounded-lg border border-line px-3 py-2"
      >
        <span class="w-10 truncate text-sm font-medium">{{ hit.title }}</span>
        <span class="min-w-0 flex-1 truncate text-xs text-dim">
          {{ hit.description }}
        </span>
        <span class="shrink-0 text-xs text-dim">
          {{ Math.round(hit.downloads / 1000) }}k
        </span>
        <button
          class="shrink-0 rounded-lg bg-panel px-3 py-1 text-xs"
          @click="installHit(hit)"
        >
          {{ t("mods.install") }}
        </button>
      </div>
    </div>
  </section>
</template>
