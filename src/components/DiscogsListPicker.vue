<script lang="ts">
/** The list chosen last, so that the next track opens straight on it. */
let lastListId = "";
</script>

<script setup lang="ts">
import { ref } from "vue";
import { invoke } from "@tauri-apps/api/core";
import type { DiscogsSearchResult } from "../types";
import DiscogsSearchResults from "./DiscogsSearchResults.vue";

defineProps<{ isDisabled?: boolean }>();
const emit = defineEmits<{ (e: "select", release: DiscogsSearchResult): void }>();

const lists = ref<{ id: number; name: string }[] | null>(null);
const listId = ref("");
const releases = ref<DiscogsSearchResult[]>([]);
const isLoading = ref(false);
const error = ref("");
const isEmpty = ref(false);

const load = async (action: () => Promise<void>) => {
  isLoading.value = true;
  error.value = "";
  try {
    await action();
  } catch (err) {
    error.value = String(err);
  } finally {
    isLoading.value = false;
  }
};

const choose = (id: string) =>
  load(async () => {
    listId.value = lastListId = id;
    isEmpty.value = false;
    releases.value = [];
    releases.value = await invoke<DiscogsSearchResult[]>("get_discogs_list", { listId: Number(id) });
    isEmpty.value = releases.value.length === 0;
  });

const open = () =>
  load(async () => {
    lists.value = await invoke<{ id: number; name: string }[]>("list_discogs_lists");
    if (lists.value.some((list) => String(list.id) === lastListId)) await choose(lastListId);
  });
</script>

<template>
  <div class="space-y-2">
    <button
      v-if="!lists"
      type="button"
      class="text-xs text-muted-foreground underline cursor-pointer hover:text-foreground disabled:cursor-not-allowed"
      :disabled="isDisabled || isLoading"
      @click="open"
    >
      {{ isLoading ? "Loading your lists..." : "Or pick from your Discogs lists" }}
    </button>
    <p v-else-if="lists.length === 0" class="text-xs text-muted-foreground">You have no Discogs list.</p>
    <template v-else>
      <select
        class="w-full px-3 py-2 rounded-md border border-input bg-background text-sm ring-offset-background focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2"
        aria-label="Discogs list"
        :value="listId"
        :disabled="isDisabled || isLoading"
        @change="choose(($event.target as HTMLSelectElement).value)"
      >
        <option value="" disabled>Choose a list...</option>
        <option v-for="list in lists" :key="list.id" :value="String(list.id)">{{ list.name }}</option>
      </select>
      <p v-if="isLoading" class="text-xs text-muted-foreground">Loading releases...</p>
      <p v-else-if="isEmpty" class="text-xs text-muted-foreground">No release in this list.</p>
      <DiscogsSearchResults
        :results="releases"
        :is-disabled="isDisabled"
        @select="emit('select', $event)"
      />
    </template>
    <p v-if="error" class="text-xs text-destructive">{{ error }}</p>
  </div>
</template>
