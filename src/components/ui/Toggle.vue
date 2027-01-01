<script setup lang="ts">
import { cn } from "../../lib/utils";

export interface ToggleProps {
  modelValue?: boolean;
  disabled?: boolean;
  ariaLabel?: string;
}

const props = withDefaults(defineProps<ToggleProps>(), {
  modelValue: false,
  disabled: false,
});

const emit = defineEmits<{
  "update:modelValue": [value: boolean];
}>();

const toggle = () => emit("update:modelValue", !props.modelValue);
</script>

<template>
  <div class="flex items-center gap-2">
    <button
      type="button"
      role="switch"
      :aria-checked="modelValue"
      :aria-label="ariaLabel"
      :disabled="disabled"
      :class="
        cn(
          'relative inline-flex h-6 w-11 shrink-0 cursor-pointer rounded-full border-2 border-transparent transition-colors duration-200 ease-in-out focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-background disabled:cursor-not-allowed disabled:opacity-50',
          modelValue ? 'bg-primary' : 'bg-input'
        )
      "
      @click="toggle"
    >
      <span
        :class="
          cn(
            'pointer-events-none inline-block h-5 w-5 transform rounded-full shadow ring-0 transition duration-200 ease-in-out',
            modelValue ? 'translate-x-5 bg-primary-foreground' : 'translate-x-0.5 bg-muted-foreground'
          )
        "
      />
    </button>
  </div>
</template>
