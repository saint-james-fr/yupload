<script setup lang="ts">
import type { ReleaseField } from "../../composables/useReleaseGroups";

/** Where a value of a grouped track comes from, with the way back to the release value. */
defineProps<{ field: ReleaseField; changed: ReleaseField[]; disabled?: boolean }>();
const emit = defineEmits<{ (e: "use-release", field: ReleaseField): void }>();
</script>

<template>
  <p class="text-xs mt-1" :data-testid="`inherited-${field}`">
    <template v-if="changed.includes(field)">
      <span class="text-amber-700 dark:text-amber-300">Changed for this track.</span>
      <button
        type="button"
        class="ml-1 underline cursor-pointer disabled:opacity-50"
        :disabled="disabled"
        @click="emit('use-release', field)"
      >
        Use release value
      </button>
    </template>
    <span v-else class="text-muted-foreground">From release</span>
  </p>
</template>
