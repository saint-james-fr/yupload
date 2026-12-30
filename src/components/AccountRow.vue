<script setup lang="ts">
import { ExternalLink } from "lucide-vue-next";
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
  <!-- Padding, icon width and gap follow the menu items above, so the columns line up. -->
  <div role="group" :aria-label="`${name} account`" class="flex items-center gap-5 px-6">
    <div class="flex w-14 shrink-0 justify-center"><slot name="icon" /></div>
    <div class="min-w-0">
      <p class="text-sm font-semibold text-foreground">{{ name }}</p>
      <div class="flex flex-wrap items-center gap-x-4 text-sm text-muted-foreground">
        <span role="status">{{ connected ? "Connected" : connecting ? "Connecting…" : "Not connected" }}</span>
        <Button v-if="!connected" :aria-label="`Connect ${name}`" variant="link" class="h-8 px-0" @click="emit('connect', $event)">
          Connect
        </Button>
        <Button v-if="openLabel" variant="link" class="h-8 px-0" @click="emit('open')">
          {{ openLabel }}
          <ExternalLink class="ml-1.5 h-4 w-4" aria-hidden="true" />
        </Button>
      </div>
    </div>
  </div>
</template>
