<script setup lang="ts">
import { useI18n } from "vue-i18n";

const { t } = useI18n();
</script>

<template>
  <section class="space-y-3">
    <h1 class="text-xl font-semibold">{{ t("home.title") }}</h1>
    <p class="text-dim">{{ t("home.intro") }}</p>
  </section>
</template>
