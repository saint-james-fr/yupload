<script setup lang="ts">
import Button from "./ui/Button.vue";
import Modal from "./ui/Modal.vue";
import PageContainer from "./layout/PageContainer.vue";
import PageHeader from "./layout/PageHeader.vue";
import FileSelectionCard from "./FileSelectionCard.vue";

const props = withDefaults(
  defineProps<{
    /** "audio" = folder/audio files + No Audio Found modal; "video" = folder/videos + No Videos Found modal */
    variant: "audio" | "video";
    selectedFolder: string | null;
    fileCount: number;
    isLoadingFolder: boolean;
    isLoadingFiles: boolean;
    isProcessing: boolean;
    noFilesFoundModalOpen: boolean;
    error?: string | null;
    /** Override default step title (e.g. "Select source") */
    title?: string;
    /** Override default step subtitle */
    subtitle?: string;
  }>(),
  { title: "Select source" }
);

const emit = defineEmits<{
  (e: "back"): void;
  (e: "select-folder"): void;
  (e: "select-files"): void;
  (e: "dismiss-no-files"): void;
}>();

const defaultSubtitleByVariant = {
  audio: "Choose a folder or add audio files.",
  video: "Choose a folder or add videos to upload to YouTube.",
};

const modalTitleByVariant = {
  audio: "No Audio Found",
  video: "No Videos Found",
};

const modalMessageByVariant = {
  audio:
    "The selected folder doesn't contain any supported audio files (e.g. MP3, WAV, FLAC). Choose another folder or add files manually.",
  video:
    "The selected folder doesn't contain any supported video files (e.g. MP4, MOV, WebM). Choose another folder or add files manually.",
};

const stepSubtitle = props.subtitle ?? defaultSubtitleByVariant[props.variant];
</script>

<template>
  <PageContainer>
    <PageHeader :title="title" :description="stepSubtitle" @back="emit('back')" />
    <div class="w-full max-w-[min(36rem,90vw)] mx-auto pt-2">
      <FileSelectionCard
        :selected-folder="selectedFolder"
        :file-count="fileCount"
        :is-loading-folder="isLoadingFolder"
        :is-loading-files="isLoadingFiles"
        :is-processing="isProcessing"
        @select-folder="emit('select-folder')"
        @select-files="emit('select-files')"
      />
      <p v-if="error" role="alert" class="mt-4 text-sm text-destructive whitespace-pre-line">{{ error }}</p>
      <Modal :open="noFilesFoundModalOpen" @close="emit('dismiss-no-files')">
        <div class="space-y-4">
          <h3 class="text-lg font-semibold">{{ modalTitleByVariant[variant] }}</h3>
          <p class="text-sm text-muted-foreground">
            {{ modalMessageByVariant[variant] }}
          </p>
          <div class="flex justify-end">
            <Button @click="emit('dismiss-no-files')" variant="default">OK</Button>
          </div>
        </div>
      </Modal>
    </div>
  </PageContainer>
</template>
