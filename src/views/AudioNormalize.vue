<script setup lang="ts">
import { ref, computed, onMounted } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";
import { useOutputFolder } from "../composables/useOutputFolder";
import { usePreferences } from "../composables/usePreferences";
import { AUDIO_EXTENSIONS } from "../lib/constants";
import { useBackendEvents } from "../lib/events";
import { FOLDERS, folderFor, folderOf } from "../lib/folders";
import { getFileName } from "../lib/path-utils";
import { withTimeout, FOLDER_LIST_TIMEOUT_MS } from "../lib/tauri-timeout";
import type { FolderContents } from "../types";
import Button from "../components/ui/Button.vue";
import SectionHeader from "../components/ui/SectionHeader.vue";
import SectionCard from "../components/ui/SectionCard.vue";
import Collapsible from "../components/ui/Collapsible.vue";
import PathDisplay from "../components/ui/PathDisplay.vue";
import PageContainer from "../components/layout/PageContainer.vue";
import PageHeader from "../components/layout/PageHeader.vue";
import SourceStepWithFileCard from "../components/SourceStepWithFileCard.vue";
import StatusAlert from "../components/StatusAlert.vue";
import AudioPreview from "../components/AudioPreview.vue";
import Modal from "../components/ui/Modal.vue";
import Toggle from "../components/ui/Toggle.vue";
import SettingsRow from "../components/ui/SettingsRow.vue";
import FolderSelectionZone from "../components/ui/FolderSelectionZone.vue";
import { Music, Loader2, XCircle, Filter, ChevronRight } from "lucide-vue-next";

const emit = defineEmits<{
  (e: "back"): void;
  (
    e: "navigate",
    view: "success",
    payload: { from: "normalize"; title: string; summary: string }
  ): void;
}>();

const audioFiles = ref<Array<{ path: string; name: string }>>([]);
const selectedFolder = ref<string | null>(null);

const isProcessing = ref(false);
const progressMessage = ref("");
const error = ref<string | null>(null);
const success = ref<string | null>(null);
const normalizationResults = ref<{ successful: string[]; failed: Array<[string, string]> } | null>(null);
const highPassFilter = ref(false);

const isLoadingFolder = ref(false);
const isLoadingFiles = ref(false);
const noFilesFoundModalOpen = ref(false);
const showCancelConfirmModal = ref(false);

const { preferences, loadPreferences, updatePreferences } = usePreferences();
const {
  outputFolder,
  isLoading: isLoadingOutput,
  error: outputFolderError,
  loadFromPreferences,
  selectFolder: selectOutputFolder,
  clear: clearOutputFolder,
} = useOutputFolder(FOLDERS.normalizedAudio);

const keepFileName = computed({
  get: () => preferences.value.preferences?.normalize_audio_add_suffix === false,
  set: (keep) => void updatePreferences({ normalize_audio_add_suffix: !keep }),
});

onMounted(async () => {
  await loadPreferences();
  await loadFromPreferences();
});

const showMessage = (payload: { message: string }) => {
  progressMessage.value = payload.message;
};
useBackendEvents({
  "audio-normalization-start": showMessage,
  "audio-normalization-complete": showMessage,
});

const canNormalize = computed(
  () => audioFiles.value.length > 0 && outputFolder.value !== null && !isProcessing.value,
);

const selectFolder = async () => {
  try {
    isLoadingFolder.value = true;
    error.value = null;
    const folderPath = await open({
      directory: true,
      multiple: false,
      // The files of its subfolders are listed too, and their preview needs the same access.
      recursive: true,
      defaultPath: folderFor(FOLDERS.audioSource, preferences.value.preferences),
    });
    if (!folderPath) return;
    updatePreferences({ last_audio_source: folderPath });
    const { audios } = await withTimeout(
      invoke<FolderContents>("list_folder_contents", { folderPath }),
      FOLDER_LIST_TIMEOUT_MS,
      "Loading folder timed out",
    );
    if (audios.length === 0) {
      noFilesFoundModalOpen.value = true;
      return;
    }
    selectedFolder.value = folderPath;
    audioFiles.value = audios.map(({ path, name }) => ({ path, name }));
  } catch (err) {
    error.value = `Failed to open the folder: ${err}`;
  } finally {
    isLoadingFolder.value = false;
  }
};

const selectAudioFiles = async () => {
  try {
    isLoadingFiles.value = true;
    error.value = null;
    const paths = await open({
      multiple: true,
      filters: [{ name: "Audio", extensions: AUDIO_EXTENSIONS }],
      defaultPath: folderFor(FOLDERS.audioSource, preferences.value.preferences),
    });
    if (!paths?.length) return;
    updatePreferences({ last_audio_source: folderOf(paths[0]) });
    audioFiles.value = [...new Set(paths)].map((path) => ({ path, name: getFileName(path) }));
  } catch (err) {
    error.value = `Failed to select audio files: ${err}`;
  } finally {
    isLoadingFiles.value = false;
  }
};

const removeAudioFile = (index: number) => {
  audioFiles.value.splice(index, 1);
};

const normalizeAudio = async () => {
  if (!canNormalize.value) return;

  isProcessing.value = true;
  error.value = null;
  success.value = null;
  normalizationResults.value = null;
  progressMessage.value = "Starting audio normalization...";

  try {
    const result = await invoke<{ successful: string[]; failed: Array<[string, string]> }>("normalize_audio_files_standalone", {
      audioPaths: audioFiles.value.map((f) => f.path),
      outputPath: outputFolder.value!,
      highPassFilter: highPassFilter.value,
      addSuffix: !keepFileName.value,
    });
    normalizationResults.value = result;

    if (result.failed.length === 0) {
      success.value = `Successfully normalized ${result.successful.length} audio file(s)!`;
      emit("navigate", "success", {
        from: "normalize",
        title: "Normalization complete",
        summary: success.value,
      });
    } else {
      success.value = `Normalized ${result.successful.length} audio file(s), ${result.failed.length} failed`;
      error.value = `Failed files:\n${result.failed.map(([path, err]) => `${getFileName(path)}: ${err}`).join("\n")}`;
    }
  } catch (err) {
    error.value = `Failed to normalize audio files: ${err}`;
  } finally {
    isProcessing.value = false;
  }
};

const goBack = () => {
  if (isProcessing.value) showCancelConfirmModal.value = true;
  else emit("back");
};

const confirmCancel = async () => {
  showCancelConfirmModal.value = false;
  try {
    await invoke("cancel_operation", { operationType: "audio_normalization" });
  } catch (err) {
    console.error("Failed to cancel operation:", err);
  }
  emit("back");
};

const clearSource = () => {
  audioFiles.value = [];
  selectedFolder.value = null;
  error.value = null;
  success.value = null;
  normalizationResults.value = null;
};
</script>

<template>
  <!-- Step 1: Select source only (centered, full viewport) -->
  <SourceStepWithFileCard
    v-if="audioFiles.length === 0"
    variant="audio"
    subtitle="Choose a folder or add audio files to normalize."
    :selected-folder="selectedFolder"
    :file-count="0"
    :is-loading-folder="isLoadingFolder"
    :is-loading-files="isLoadingFiles"
    :is-processing="false"
    :no-files-found-modal-open="noFilesFoundModalOpen"
    :error="error"
    @back="goBack"
    @select-folder="selectFolder"
    @select-files="selectAudioFiles"
    @dismiss-no-files="noFilesFoundModalOpen = false"
  />

  <!-- Step 2: Rest of flow (source already selected) -->
  <PageContainer v-else>
    <PageHeader
      title="Audio Normalization"
      description="Get consistent volume across your tracks so they sound even in playlists or videos. Optionally tame vinyl rumble, then export the batch in one go."
      @back="goBack"
    />

    <!-- Step Navigation (like unified flow) -->
    <div v-if="!isProcessing" class="mb-6 flex items-center gap-2 text-sm">
      <button
        type="button"
        @click="clearSource"
        class="text-muted-foreground hover:text-foreground cursor-pointer"
      >
        1. Source
      </button>
      <ChevronRight class="h-4 w-4 text-muted-foreground shrink-0" />
      <span class="font-semibold text-primary">2. Normalize</span>
    </div>

    <!-- Technical details about normalization -->
    <div class="mt-6">
      <Collapsible label="Technical details" body-id="normalize-loudness">
        <p><strong>Peak normalization.</strong> One constant gain per file brings its true peak to −1 dBTP. No compression or limiting: dynamics are untouched.</p>
      </Collapsible>
    </div>

    <!-- Section: Audio files -->
    <section class="space-y-2 mt-8">
      <SectionHeader label="Audio files" description="Files to normalize. Remove any you don't want in the batch." />
      <SectionCard padding="compact">
        <div class="space-y-2">
        <div class="flex items-center justify-between mb-4">
          <h2 class="text-sm font-semibold flex items-center gap-2 text-foreground">
            <Music class="h-5 w-5 text-muted-foreground" />
            List
          </h2>
          <span class="text-xs text-muted-foreground">{{ audioFiles.length }} file(s)</span>
        </div>

        <AudioPreview :file-path="audioFiles[0].path" label="Preview" :compact="true" class="mb-4" />

        <div class="space-y-1 max-h-[400px] overflow-y-auto">
          <div
            v-for="(file, index) in audioFiles"
            :key="file.path"
            class="w-full text-left p-3 rounded-lg border-2 border-border bg-muted/20 hover:bg-muted/30 flex items-center justify-between gap-2"
          >
            <div class="flex-1 min-w-0">
              <div class="font-medium truncate">{{ file.name }}</div>
              <PathDisplay :path="file.path" class="text-xs text-muted-foreground" />
            </div>
            <button
              @click="removeAudioFile(index)"
              class="cursor-pointer text-muted-foreground hover:text-destructive p-1"
              :aria-label="`Remove ${file.name}`"
              :disabled="isProcessing"
            >
              <XCircle class="h-4 w-4" />
            </button>
          </div>
        </div>

        <Button
          variant="ghost"
          size="sm"
          @click="clearSource"
          class="mt-3 w-full justify-center"
        >
          Change source
        </Button>
      </div>
      </SectionCard>
    </section>

    <!-- Section: Options -->
    <section class="space-y-2 mt-8">
      <SectionHeader label="Options" description="Optional high-pass for vinyl." />
      <SectionCard class="space-y-4">
        <SettingsRow
          :icon="Filter"
          title="30Hz high-pass filter"
          description="Removes subsonic noise that takes up headroom."
        >
          <Toggle
            v-model="highPassFilter"
            :disabled="isProcessing"
            aria-label="30Hz high-pass filter"
          />
        </SettingsRow>
        <Collapsible label="Technical details" body-id="normalize-options" class="mt-2">
          <p><strong>High-pass.</strong> 30 Hz filter removes subsonic and vinyl rumble before the peak is measured.</p>
        </Collapsible>
      </SectionCard>
    </section>

    <!-- Section: Output & normalize -->
    <section class="space-y-2 mt-8">
      <SectionHeader label="Output & normalize" description="Run the batch once the output folder is set." />
      <SectionCard class="space-y-6">
        <Collapsible label="Technical details" body-id="normalize-output" class="mb-2">
          <p>
            <strong>Output format.</strong>
            Input format is preserved: MP3 → MP3, WAV → WAV, FLAC → FLAC, M4A/AAC → M4A, OGG → OGG, AIFF → AIFF.
            All output is 44.1 kHz, stereo (WAV 16-bit, MP3 320 kbps, FLAC lossless, etc.).
            By default, files are written as the original name stem plus
            <code class="rounded bg-muted px-1">-normalized.{same extension}</code>
            (e.g. <code class="rounded bg-muted px-1">song.mp3</code> → <code class="rounded bg-muted px-1">song-normalized.mp3</code>) in the chosen folder.
            When a file of that name is already there, a number is added: no file is ever replaced.
          </p>
        </Collapsible>
        <SettingsRow
          :icon="Filter"
          title="Keep the original file name"
          description="Off: “-normalized” is added to the name. Your original files are never replaced."
        >
          <Toggle v-model="keepFileName" :disabled="isProcessing" aria-label="Keep the original file name" />
        </SettingsRow>
        <FolderSelectionZone
          :value="outputFolder"
          label="Output folder"
          description="Normalized files will be written here. Uses your preferred path if set in Settings."
          empty-message="Not selected"
          :is-loading="isLoadingOutput"
          :disabled="isProcessing"
          @select="selectOutputFolder"
          @clear="clearOutputFolder"
        />
        <div class="pt-4 border-t border-border">
          <Button
            @click="normalizeAudio"
            :disabled="!canNormalize"
            class="w-full text-lg py-6 font-semibold"
            size="lg"
            variant="default"
          >
            <Music v-if="!isProcessing" class="h-5 w-5 mr-2" />
            <Loader2 v-else class="h-5 w-5 mr-2 animate-spin" />
            <span v-if="isProcessing">Normalizing...</span>
            <span v-else>Normalize audio ({{ audioFiles.length }})</span>
          </Button>
        </div>
      </SectionCard>
    </section>

    <!-- Progress -->
    <div v-if="isProcessing || normalizationResults" class="space-y-4 mt-8">
      <SectionCard v-if="isProcessing" role="status">
        <SectionHeader label="Normalization progress" class="mb-2" />
        <p class="text-sm text-muted-foreground">{{ progressMessage }}</p>
      </SectionCard>

      <SectionCard v-if="normalizationResults">
        <SectionHeader label="Results" class="mb-2" />
        <div class="text-sm space-y-2">
          <div class="text-green-400">✓ Successful: {{ normalizationResults.successful.length }}</div>
          <div v-if="normalizationResults.failed.length > 0" class="text-destructive">✗ Failed: {{ normalizationResults.failed.length }}</div>
          <div v-if="normalizationResults.successful.length > 0" class="mt-4">
            <SectionHeader label="Normalized files" />
            <div class="mt-2 space-y-1 max-h-48 overflow-y-auto text-xs text-muted-foreground">
              <div v-for="file in normalizationResults.successful" :key="file">
                <PathDisplay :path="file" filename-only />
              </div>
            </div>
          </div>
        </div>
      </SectionCard>
    </div>

    <!-- Status Messages -->
    <StatusAlert v-if="error" type="error" :message="error" />
    <StatusAlert v-if="outputFolderError" type="error" :message="outputFolderError" />
    <StatusAlert v-if="success" type="success" :message="success" :auto-dismiss="true" />

    <!-- Modal: Cancel Operation Confirmation -->
    <Modal :open="showCancelConfirmModal" @close="showCancelConfirmModal = false">
      <div class="space-y-4">
        <h3 class="text-lg font-semibold">Cancel Operation?</h3>
        <p class="text-sm text-muted-foreground">
          Audio normalization is in progress. Are you sure you want to cancel? This will stop the current operation.
        </p>
        <div class="flex justify-end gap-2">
          <Button @click="showCancelConfirmModal = false" variant="outline">No, Continue</Button>
          <Button @click="confirmCancel" variant="destructive">Yes, Cancel</Button>
        </div>
      </div>
    </Modal>
  </PageContainer>
</template>
