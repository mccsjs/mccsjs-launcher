import { defineStore } from "pinia";
import { ref } from "vue";
import { call } from "@/api/invoke";

export interface Account {
  uuid: string;
  name: string;
  kind: "microsoft" | "offline";
}

export const useAuthStore = defineStore("auth", () => {
  const accounts = ref<Account[]>([]);
  const error = ref<string | null>(null);

  async function load() {
    const result = await call<Account[]>("account_list");
    if (result.ok) {
      accounts.value = result.data;
      error.value = null;
    } else {
      error.value = result.error.message;
    }
  }

  async function remove(uuid: string) {
    const result = await call<void>("auth_logout", { uuid });
    if (result.ok) {
      await load();
    } else {
      error.value = result.error.message;
    }
  }

  return { accounts, error, load, remove };
});
