<script setup lang="ts">
import { type Component } from "vue";
import { useOutputFolder } from "../../composables/useOutputFolder";
import { usePreferences } from "../../composables/usePreferences";
import type { FolderRule } from "../../lib/folders";
import FolderSelectionZone from "../ui/FolderSelectionZone.vue";

const props = defineProps<{
  preference: NonNullable<FolderRule["preferred"]>;
  title: string;
  description: string;
  icon: Component;
}>();

const { preferences, updatePreferences } = usePreferences();
const { isLoading, error, selectFolder } = useOutputFolder({ preferred: props.preference });
</script>

<template>
  <div class="space-y-4">
    <div class="flex items-center gap-2">
      <component :is="icon" class="h-4 w-4 text-muted-foreground" />
      <h3 class="text-sm font-medium text-foreground">{{ title }}</h3>
    </div>
    <p class="text-xs text-muted-foreground -mt-2">{{ description }}</p>
    <div class="pt-2">
      <FolderSelectionZone
        :value="preferences.preferences?.[preference] ?? null"
        :label="`Current ${title.toLowerCase()}`"
        :empty-message="`No ${title.toLowerCase()} set`"
        :is-loading="isLoading"
        @select="selectFolder"
        @clear="updatePreferences({ [preference]: null })"
      />
      <p v-if="error" role="alert" class="mt-2 text-xs text-destructive">{{ error }}</p>
    </div>
  </div>
</template>
