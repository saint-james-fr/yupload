<script setup lang="ts">
import { computed } from "vue";
import { cn } from "../../lib/utils";

export interface PageContainerProps {
  maxWidth?: "xl" | "7xl";
  class?: string;
}

const props = withDefaults(defineProps<PageContainerProps>(), {
  maxWidth: "7xl",
});

const containerClass = computed(() =>
  cn(
    "min-h-screen p-4 md:p-8 bg-background animate-fadeInUp",
    props.class
  )
);

const innerClass = computed(() => [props.maxWidth === "xl" ? "max-w-xl" : "max-w-7xl", "mx-auto space-y-6"]);
</script>

<template>
  <div :class="containerClass">
    <div :class="innerClass">
      <slot />
    </div>
  </div>
</template>
