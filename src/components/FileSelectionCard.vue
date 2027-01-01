<script setup lang="ts">
import { Folder, Loader2, Files } from "lucide-vue-next";
import PathDisplay from "./ui/PathDisplay.vue";

export interface FileSelectionCardProps {
  selectedFolder: string | null;
  fileCount?: number;
  isLoadingFolder?: boolean;
  isLoadingFiles?: boolean;
  isProcessing?: boolean;
}

withDefaults(defineProps<FileSelectionCardProps>(), {
  fileCount: 0,
  isLoadingFolder: false,
  isLoadingFiles: false,
  isProcessing: false,
});

const emit = defineEmits<{
  (e: "select-folder"): void;
  (e: "select-files"): void;
}>();
</script>

<template>
  <div class="flex items-center justify-center gap-6 md:gap-8">
    <!-- Folder Card -->
    <button
      @click="emit('select-folder')"
      :disabled="isProcessing || isLoadingFolder"
      class="file-selection-card group rounded-xl border-2 border-border shadow-sm relative flex flex-col items-center justify-center transition-all duration-200 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 disabled:opacity-50 disabled:cursor-not-allowed cursor-pointer p-10 md:p-12 gap-4"
    >
      <div class="relative transition-transform duration-200 ease-out group-hover:rotate-[5deg] group-hover:-translate-y-1 group-active:translate-y-0 h-16 w-16 md:h-20 md:w-20">
        <Loader2
          v-if="isLoadingFolder"
          class="h-16 w-16 md:h-20 md:w-20 text-primary animate-spin"
        />
        <Folder
          v-else
          class="h-16 w-16 md:h-20 md:w-20 text-primary transition-colors group-hover:text-primary-accent"
          stroke-width="1.5"
        />
      </div>
      <div class="flex items-center gap-1.5 text-muted-foreground group-hover:text-foreground transition-colors text-sm">
        <span>Folder</span>
      </div>
    </button>

    <!-- File Card -->
    <button
      @click="emit('select-files')"
      :disabled="isProcessing || isLoadingFiles"
      class="file-selection-card group rounded-xl border-2 border-border shadow-sm relative flex flex-col items-center justify-center transition-all duration-200 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 disabled:opacity-50 disabled:cursor-not-allowed cursor-pointer p-10 md:p-12 gap-4"
    >
      <div class="relative transition-transform duration-200 ease-out group-hover:rotate-[5deg] group-hover:-translate-y-1 group-active:translate-y-0 h-16 w-16 md:h-20 md:w-20">
        <Loader2
          v-if="isLoadingFiles"
          class="h-16 w-16 md:h-20 md:w-20 text-primary animate-spin"
        />
        <slot v-else name="file-icon">
          <Files
            class="h-16 w-16 md:h-20 md:w-20 text-primary transition-colors group-hover:text-primary-accent"
            stroke-width="1.5"
          />
        </slot>
      </div>
      <div class="flex items-center gap-1.5 text-muted-foreground group-hover:text-foreground transition-colors text-sm">
        <span>Files</span>
      </div>
    </button>
  </div>

  <!-- Bundle Explanation -->
  <p class="mt-4 text-xs text-muted-foreground/70 text-center max-w-2xl mx-auto leading-relaxed">
    Selecting a folder bundles audio and images together for video content. Automatically loads all audio files recursively from subdirectories.
  </p>

  <!-- Status Info -->
  <div v-if="selectedFolder || fileCount > 0" class="mt-6 flex flex-col gap-2 text-sm">
    <div v-if="selectedFolder" class="flex items-center gap-2 text-muted-foreground">
      <Folder class="h-3.5 w-3.5 shrink-0" />
      <span><span class="font-medium text-foreground">Folder:</span> <PathDisplay :path="selectedFolder" filename-only /></span>
    </div>
    <div v-if="fileCount > 0" class="text-muted-foreground">
      <span class="font-medium text-foreground">{{ fileCount }}</span> file(s) selected
    </div>
  </div>
</template>

<style scoped>
.file-selection-card > * {
  position: relative;
}
</style>
