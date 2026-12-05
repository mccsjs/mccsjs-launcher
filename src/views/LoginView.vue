<script setup lang="ts">
import type { UnlistenFn } from "@tauri-apps/api/event";
import { listen } from "@tauri-apps/api/event";
import { openUrl } from "@tauri-apps/plugin-opener";
import { onMounted, onUnmounted, ref } from "vue";
import { useI18n } from "vue-i18n";
import { call } from "@/api/invoke";
import { useAuthStore } from "@/stores/auth";

interface DeviceAuth {
  userCode: string;
  verificationUri: string;
  message: string;
  expiresIn: number;
  interval: number;
}

const { t } = useI18n();
const store = useAuthStore();
const device = ref<DeviceAuth | null>(null);
const busy = ref(false);
const error = ref<string | null>(null);
const offlineName = ref("");
const unlisteners: UnlistenFn[] = [];

async function startMicrosoft() {
  busy.value = true;
  error.value = null;
  const result = await call<DeviceAuth>("auth_device_code_start");
  busy.value = false;
  if (result.ok) {
    device.value = result.data;
    void openUrl(result.data.verificationUri);
  } else {
    error.value = result.error.message;
  }
}

async function addOffline() {
  error.value = null;
  const result = await call("auth_add_offline", { name: offlineName.value });
  if (result.ok) {
    offlineName.value = "";
    await store.load();
  } else {
    error.value = result.error.message;
  }
}

onMounted(async () => {
  await store.load();
  unlisteners.push(
    await listen("auth://complete", () => {
      device.value = null;
      void store.load();
    }),
  );
  unlisteners.push(
    await listen<{ message?: string }>("auth://error", (event) => {
      error.value = event.payload?.message ?? t("common.callFailed");
    }),
  );
});

onUnmounted(() => {
  unlisteners.forEach((fn) => fn());
  unlisteners.length = 0;
});
</script>

<template>
  <section class="space-y-6">
    <h1 class="text-xl font-semibold">{{ t("login.title") }}</h1>
    <p v-if="error" class="text-sm text-red-400">{{ error }}</p>

    <div class="grid grid-cols-2 gap-4">
      <div class="space-y-3 rounded-xl border border-line bg-panel p-4">
        <div class="font-medium">{{ t("login.microsoft") }}</div>
        <p class="text-xs text-dim">{{ t("login.microsoftHint") }}</p>
        <button
          class="rounded-lg bg-accent px-3 py-1.5 text-sm text-white disabled:opacity-50"
          :disabled="busy"
          @click="startMicrosoft"
        >
          {{ t("login.microsoft") }}
        </button>
        <div v-if="device" class="space-y-2 rounded-lg bg-bg p-3 text-sm">
          <div class="text-dim">{{ t("login.deviceHint") }}</div>
          <div class="text-2xl font-bold tracking-widest">{{ device.userCode }}</div>
          <button class="text-accent underline" @click="openUrl(device.verificationUri)">
            {{ t("login.openLink") }}
          </button>
          <div class="text-xs text-dim">{{ t("login.waiting") }}</div>
        </div>
      </div>

      <div class="space-y-3 rounded-xl border border-line bg-panel p-4">
        <div class="font-medium">{{ t("login.offline") }}</div>
        <input
          v-model="offlineName"
          class="w-full rounded-lg border border-line bg-bg px-3 py-1.5 text-sm outline-none focus:border-accent"
          :placeholder="t('login.namePlaceholder')"
        />
        <button
          class="rounded-lg bg-accent px-3 py-1.5 text-sm text-white"
          @click="addOffline"
        >
          {{ t("login.add") }}
        </button>
      </div>
    </div>

    <div class="space-y-2">
      <div class="text-sm text-dim">{{ t("login.accounts") }}</div>
      <p v-if="store.accounts.length === 0" class="text-sm text-dim">
        {{ t("login.noAccounts") }}
      </p>
      <div
        v-for="account in store.accounts"
        :key="account.uuid"
        class="flex items-center justify-between rounded-lg bg-panel px-3 py-2"
      >
        <div class="flex items-center gap-3">
          <span class="font-medium">{{ account.name }}</span>
          <span class="rounded bg-bg px-2 py-0.5 text-xs text-dim">
            {{ account.kind === "microsoft" ? t("login.microsoftKind") : t("login.offlineKind") }}
          </span>
        </div>
        <button class="text-xs text-dim hover:text-red-400" @click="store.remove(account.uuid)">
          {{ t("login.logout") }}
        </button>
      </div>
    </div>
  </section>
</template>
