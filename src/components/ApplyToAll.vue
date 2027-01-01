<script setup lang="ts">
import { CheckCircle2, Copy } from "lucide-vue-next";
import Callout from "./ui/Callout.vue";

/** Copies one field of the selected video to all the others. */
defineProps<{ what: string; count: number; applied: boolean; disabled?: boolean }>();
const emit = defineEmits<{ (e: "apply"): void }>();
</script>

<template>
  <Callout variant="action" class="mt-3">
    <div class="space-y-2">
      <p class="text-sm leading-relaxed">
        Apply the current {{ what }} to all videos. You can still change individual videos later.
      </p>
      <button
        type="button"
        :disabled="disabled"
        class="inline-flex items-center gap-2 px-3 py-1.5 rounded-md text-sm font-medium transition-all duration-200 cursor-pointer hover:bg-primary/20 hover:text-primary disabled:opacity-50 disabled:cursor-not-allowed"
        :class="
          applied
            ? 'text-green-400 bg-green-500/20'
            : 'text-primary underline decoration-2 underline-offset-2 decoration-primary/50 hover:decoration-primary'
        "
        @click="emit('apply')"
      >
        <component :is="applied ? CheckCircle2 : Copy" class="h-4 w-4 shrink-0" />
        <span>{{ applied ? "Applied to all videos" : `Apply to all ${count} videos` }}</span>
      </button>
    </div>
  </Callout>
</template>
