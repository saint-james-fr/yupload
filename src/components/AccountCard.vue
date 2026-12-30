<script setup lang="ts">
import { ExternalLink, Loader2 } from "lucide-vue-next";
import Button from "./ui/Button.vue";

defineProps<{
  name: string;
  connected: boolean;
  connecting: boolean;
  /** What the browser button opens. No button without it. */
  openLabel?: string;
}>();

const emit = defineEmits<{
  (e: "connect", event: Event): void;
  (e: "open"): void;
}>();
</script>

<template>
  <div
    role="group"
    :aria-label="`${name} account`"
    class="flex flex-wrap items-center gap-3 rounded-lg border-2 border-border bg-card px-4 py-2"
  >
    <slot name="icon" />
    <div class="min-w-0 flex-1">
      <p class="text-sm font-semibold text-foreground">{{ name }}</p>
      <p class="text-xs text-muted-foreground" role="status">
        {{ connected ? "Connected" : connecting ? "Connecting…" : "Not connected" }}
      </p>
    </div>
    <Button v-if="!connected" :aria-label="`Connect ${name}`" variant="outline" size="sm" @click="emit('connect', $event)">
      <Loader2 v-if="connecting" class="mr-2 h-4 w-4 animate-spin" aria-hidden="true" />
      Connect
    </Button>
    <Button v-if="openLabel" variant="outline" size="sm" @click="emit('open')">
      {{ openLabel }}
      <ExternalLink class="ml-2 h-4 w-4" aria-hidden="true" />
    </Button>
  </div>
</template>
