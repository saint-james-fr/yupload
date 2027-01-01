<script setup lang="ts">
import { computed, watch, ref, nextTick, onMounted } from "vue";
import { useUnifiedUploadFlow } from "../composables/useUnifiedUploadFlow";
import { audioBatch } from "../lib/mcp/audioBatch";
import { metadataProblem } from "../lib/uploads";
import { phaseLabel, useUploadSession } from "../composables/useUploadJobs";
import Button from "../components/ui/Button.vue";
import Card from "../components/ui/Card.vue";
import Modal from "../components/ui/Modal.vue";
import PageContainer from "../components/layout/PageContainer.vue";
import PageHeader from "../components/layout/PageHeader.vue";
import TwoPanelLayout from "../components/layout/TwoPanelLayout.vue";
import ReleaseTrackList from "../components/unified-upload/ReleaseTrackList.vue";
import InheritedNote from "../components/unified-upload/InheritedNote.vue";
import EmptyState from "../components/EmptyState.vue";
import StatusAlert from "../components/StatusAlert.vue";
import AudioOptions from "../components/AudioOptions.vue";
import ImageAssignmentPanel from "../components/ImageAssignmentPanel.vue";
import AudioPreview from "../components/AudioPreview.vue";
import VideoMetadataEditor from "../components/VideoMetadataEditor.vue";
import Callout from "../components/ui/Callout.vue";
import SectionHeader from "../components/ui/SectionHeader.vue";
import BottomNavigation from "../components/ui/BottomNavigation.vue";
import SourceStepWithFileCard from "../components/SourceStepWithFileCard.vue";
import UnifiedUploadOptionsStep from "../components/unified-upload/UnifiedUploadOptionsStep.vue";
import PipelineProgress from "../components/PipelineProgress.vue";
import { 
  FileVideo, 
  ChevronLeft, 
  ChevronRight, 
  Music,
  Unlock
} from "lucide-vue-next";

const props = defineProps<{ sessionId?: number }>();

const emit = defineEmits<{
  (e: "queue"): void;
  (e: "back"): void;
  (
    e: "navigate",
    view: "success",
    payload: { from: "unified-upload"; title: string; summary: string }
  ): void;
}>();

const flow = useUnifiedUploadFlow();
const {
  audioTracks,
  selectedFolder,
  folderContents,
  imageThumbnails,
  isLoadingFolder,
  isLoadingFiles,
  noFilesFoundModalOpen,
  dismissNoFilesModal,
  selectedAudioIndex,
  selectedAudio,
  videoMetadata,
  selectedVideoMetadata,
  releases,
  editingGroup,
  groupTracks,
  selectGroup,
  useReleaseValue,
  getPairStatus,
  // Images
  currentImagePath,
  currentImageUrl,
  currentImageStyle,
  currentFitMode,
  currentBackgroundPath,
  currentBackgroundUrl,
  currentBackgroundPredefinedId,
  previewImage,
  previewError,
  isGeneratingPreview,
  predefinedBackgrounds,
  isLoadingPredefinedBackgrounds,
  predefinedBackgroundsLoadError,
  userBackgrounds,
  isLoadingUserBackgrounds,
  userBackgroundsLoadError,
  favoriteBackgroundId,
  setFavoriteBackground,
  selectImageFile,
  selectImageFromFolder,
  setImageUrl,
  applyImageFromUrl,
  hasSelectedImage,
  isImageEditorOpen,
  editingImageSrc,
  openImageEditor,
  closeImageEditor,
  handleEditedImage,
  previousGeneratedImages,
  selectPreviousGeneratedImage,
  selectBackgroundFile,
  setBackgroundFromUrl,
  setBackgroundPredefined,
  importBackground,
  // Discogs
  discogs,
  discogsImages,
  isLoadingDiscogsImages,
  setDiscogsSearchQuery,
  searchDiscogsReleasesForArt,
  selectDiscogsReleaseForImage,
  // Options and run
  currentStep,
  error,
  success,
  saveVideosLocally,
  outputFolder,
  setOutputFolder,
  selectOutputFolder,
  normalizeAudio,
  setNormalizeAudio,
  highPassFilter,
  setHighPassFilter,
  exportNormalizedAudio,
  audioExportFolder,
  canProceedToImages,
  canProceedToMetadata,
  canProceedToOptions,
  canCreateAndUpload,
  pendingTracks,
  uploadProblem,
  isProcessing,
  isRunActive,
  unifiedPipeline,
  selectFolder,
  selectAudioFiles,
  selectAudioTrack,
  removeAudioTrack,
  clearSource,
  updateVideoMetadata,
  linkReleaseToSelection,
  applyDescriptionTemplate,
  createAndUpload,
  cancelOperation,
  cancelItem,
  youtube,
} = flow;
const {
  isAuthenticated: isDiscogsAuthenticated,
  error: discogsError,
  searchQuery: discogsSearchQuery,
  searchResults: discogsSearchResults,
  isSearching: isSearchingDiscogs,
} = discogs;

const showConnectModal = ref(false);

// Redirect back if YouTube is not authenticated
onMounted(async () => {
  await youtube.checkAuthStatus();
  if (!youtube.isAuthenticated.value) {
    emit("back");
  }
});

const selectedTrackStatusCallout = computed(() => {
  if (selectedAudioIndex.value === null) return null;
  const track = audioTracks.value[selectedAudioIndex.value];
  if (!track) return null;
  if (getPairStatus(track.path) === "assigned") return { variant: "success" as const, message: "Image assigned." };
  return { variant: "warning" as const, message: "No image assigned. Choose an image below." };
});

const selectedTrackMetadata = computed(() => {
  if (selectedAudioIndex.value === null) return null;
  const track = audioTracks.value[selectedAudioIndex.value];
  return track?.metadata ?? null;
});

const hasPreviousTrack = computed(
  () => selectedAudioIndex.value !== null && selectedAudioIndex.value > 0
);

const hasNextTrack = computed(
  () =>
    selectedAudioIndex.value !== null &&
    audioTracks.value.length > 1 &&
    selectedAudioIndex.value < audioTracks.value.length - 1
);

const trackLabel = (path: string) => {
  const track = audioTracks.value.find((t) => t.path === path);
  if (!track) return "";
  const { artist, title } = track.metadata ?? {};
  if (artist && title) return `${artist} - ${title}`;
  return title || artist || track.name;
};

/** Fields the selected track changed, or null when it is not part of a release. */
const changedFields = computed(() => {
  const path = selectedAudio.value?.path;
  const group = path && !editingGroup.value ? releases.groupOf(path) : null;
  return group ? (group.changed[path!] ?? []) : null;
});

const videoStatus = (trackPath: string): "success" | "warning" | "muted" => {
  const metadata = videoMetadata.value.get(trackPath);
  if (!metadata?.title.trim()) return "muted";
  return metadataProblem(metadata) || !metadata.description.trim() ? "warning" : "success";
};

const rightPanelStartRef = ref<HTMLElement | null>(null);
const progressSectionRef = ref<HTMLElement | null>(null);

watch(selectedAudioIndex, () => {
  nextTick(() => {
    rightPanelStartRef.value?.scrollIntoView({ behavior: "smooth", block: "start" });
  });
});

watch(isProcessing, (processing) => {
  if (processing) {
    nextTick(() => {
      progressSectionRef.value?.scrollIntoView({ behavior: "smooth", block: "start" });
    });
  }
});

watch(currentStep, (newStep) => {
  if (newStep === 'metadata' || newStep === 'options') {
    nextTick(() => {
      window.scrollTo({ top: 0, behavior: 'smooth' });
    });
  }
});

// Leaving does not stop a run: the screen is kept alive until it has been seen.
const handleBack = () => emit("back");

const { mustWait } = useUploadSession(() => props.sessionId, {
  running: () => isProcessing.value || isRunActive.value,
  filled: () => audioTracks.value.length > 0,
  label: () => phaseLabel(unifiedPipeline.value.phases),
});

const handleCreateAndUpload = async () => {
  if (!youtube.isAuthenticated.value) {
    showConnectModal.value = true;
    return;
  }

  // Check if save is enabled but no output folder
  if (saveVideosLocally.value && !outputFolder.value) {
    error.value = "Please select an output folder to save videos locally.";
    return;
  }

  if (mustWait.value) {
    emit("queue");
    return;
  }

  await createAndUpload();
  // Everything is on YouTube: nothing is left to do here.
  if (success.value && pendingTracks.value.length === 0) {
    emit("navigate", "success", { from: "unified-upload", title: "Upload complete", summary: success.value });
  }
};

defineExpose({ start: handleCreateAndUpload, batch: audioBatch(flow) });

const connectYouTubeAndProceed = async () => {
  showConnectModal.value = false;
  await youtube.authenticate();
  if (youtube.isAuthenticated.value) {
    await handleCreateAndUpload();
  }
};


const setSaveVideosLocally = (v: boolean) => {
  saveVideosLocally.value = v;
};
const setExportNormalizedAudio = (v: boolean) => {
  exportNormalizedAudio.value = v;
};
const isSelectingOutputFolder = ref(false);
const handleSelectOutputFolder = async () => {
  isSelectingOutputFolder.value = true;
  try {
    await selectOutputFolder();
  } finally {
    isSelectingOutputFolder.value = false;
  }
};
const handleSelectAudioExportFolder = () => {
  audioExportFolder.selectFolder();
};
const handleClearOutputFolder = () => {
  setOutputFolder(null);
};
const handleClearAudioExportFolder = () => {
  audioExportFolder.clear();
};
</script>

<template>
  <!-- Step 1: Source (global step component) -->
  <SourceStepWithFileCard
    v-if="currentStep === 'source' && audioTracks.length === 0"
    variant="audio"
    title="Select source"
    subtitle="Choose a folder or add audio files to create videos and upload to YouTube."
    :selected-folder="selectedFolder"
    :file-count="audioTracks.length"
    :is-loading-folder="isLoadingFolder"
    :is-loading-files="isLoadingFiles"
    :is-processing="isProcessing"
    :no-files-found-modal-open="noFilesFoundModalOpen"
    :error="error"
    @back="handleBack"
    @select-folder="selectFolder"
    @select-files="selectAudioFiles"
    @dismiss-no-files="dismissNoFilesModal"
  />

  <!-- Step 2-4: Main Flow -->
  <PageContainer v-else>
    <PageHeader
      title="Upload to YouTube"
      @back="handleBack"
    />

    <!-- Step Navigation -->
    <div v-if="currentStep !== 'processing'" class="mb-6 flex items-center gap-2 text-sm">
      <button
        @click="clearSource"
        :class="currentStep === 'source' ? 'font-semibold text-primary cursor-pointer' : 'text-muted-foreground hover:text-foreground cursor-pointer'"
      >
        1. Source
      </button>
      <ChevronRight class="h-4 w-4 text-muted-foreground" />
      <button
        @click="canProceedToImages && (currentStep = 'images')"
        :disabled="!canProceedToImages"
        :class="[
          currentStep === 'images' ? 'font-semibold text-primary cursor-pointer' : 'text-muted-foreground',
          canProceedToImages ? 'hover:text-foreground cursor-pointer' : 'opacity-50 cursor-not-allowed'
        ]"
      >
        2. Images
      </button>
      <ChevronRight class="h-4 w-4 text-muted-foreground" />
      <button
        @click="canProceedToMetadata && (currentStep = 'metadata')"
        :disabled="!canProceedToMetadata"
        :class="[
          currentStep === 'metadata' ? 'font-semibold text-primary cursor-pointer' : 'text-muted-foreground',
          canProceedToMetadata ? 'hover:text-foreground cursor-pointer' : 'opacity-50 cursor-not-allowed'
        ]"
      >
        3. Metadata
      </button>
      <ChevronRight class="h-4 w-4 text-muted-foreground" />
      <button
        @click="canProceedToOptions && (currentStep = 'options')"
        :disabled="!canProceedToOptions"
        :class="[
          currentStep === 'options' ? 'font-semibold text-primary cursor-pointer' : 'text-muted-foreground',
          canProceedToOptions ? 'hover:text-foreground cursor-pointer' : 'opacity-50 cursor-not-allowed'
        ]"
      >
        4. Options
      </button>
    </div>

    <!-- Step 2: Image Assignment -->
    <div v-if="currentStep === 'images'" class="space-y-6">
      <TwoPanelLayout
        left-title="Audio Tracks"
        right-title="Image Assignment"
        :items-count="audioTracks.length"
        :selected-index="selectedAudioIndex"
      >
        <template #left-icon>
          <Music class="h-5 w-5" />
        </template>

        <template #left-panel>
          <div class="flex flex-col h-full min-h-0">
            <div v-if="audioTracks.length === 0" class="flex-1 flex items-center justify-center">
              <EmptyState
                icon="music"
                message="No audio tracks selected"
                hint="Select a folder or add audio files"
              />
            </div>

            <ReleaseTrackList
              v-else
              :tracks="audioTracks"
              :groups="releases.groups.value"
              :selected-index="selectedAudioIndex"
              :selected-group-id="editingGroup?.id ?? null"
              @select-group="selectGroup"
              :status="getPairStatus"
              :disabled="isProcessing"
              @select="selectAudioTrack"
              @remove="removeAudioTrack"
              @group="groupTracks"
              @leave="releases.leave"
              @ungroup="releases.ungroup"
            >
              <template #default="{ track }">
                <div class="flex flex-col min-w-0">
                  <span class="text-sm font-medium truncate block">{{ trackLabel(track.path) }}</span>
                  <span v-if="trackLabel(track.path) !== track.name" class="text-xs text-muted-foreground truncate block">
                    {{ track.name }}
                  </span>
                </div>
              </template>
            </ReleaseTrackList>

            <Button
              variant="ghost"
              size="sm"
              @click="clearSource"
              class="mt-3 w-full justify-center shrink-0"
            >
              Change source
            </Button>
          </div>
        </template>

        <template #right-panel>
          <div ref="rightPanelStartRef" class="space-y-6">
            <Callout v-if="editingGroup" variant="info">
              <strong>{{ editingGroup.name }}</strong>: what you set here applies to its
              {{ editingGroup.trackPaths.length }} tracks, except where a track was changed.
            </Callout>
            <section v-else-if="selectedAudioIndex !== null" class="space-y-2">
              <SectionHeader label="Track preview" />
              <AudioPreview
                :file-path="audioTracks[selectedAudioIndex]?.path ?? null"
                label=""
                :compact="true"
              />
              <div v-if="selectedTrackMetadata && (selectedTrackMetadata.artist || selectedTrackMetadata.title || selectedTrackMetadata.album)" class="text-xs text-muted-foreground space-y-0.5 pt-1">
                <div v-if="selectedTrackMetadata.artist" class="truncate">
                  <span class="font-medium">Artist:</span> {{ selectedTrackMetadata.artist }}
                </div>
                <div v-if="selectedTrackMetadata.title" class="truncate">
                  <span class="font-medium">Title:</span> {{ selectedTrackMetadata.title }}
                </div>
                <div v-if="selectedTrackMetadata.album" class="truncate">
                  <span class="font-medium">Album:</span> {{ selectedTrackMetadata.album }}
                </div>
              </div>
              <Callout
                v-if="selectedTrackStatusCallout"
                :variant="selectedTrackStatusCallout.variant"
                class="mt-3"
              >
                {{ selectedTrackStatusCallout.message }}
              </Callout>
            </section>
            <InheritedNote
              v-if="changedFields"
              field="image"
              :changed="changedFields"
              :disabled="isProcessing"
              @use-release="useReleaseValue"
            />
            <ImageAssignmentPanel
              :selected-audio-index="selectedAudioIndex"
              :audio-tracks="audioTracks"
              :current-image-path="currentImagePath"
              :current-image-url="currentImageUrl"
              :current-image-style="currentImageStyle"
              :current-fit-mode="currentFitMode"
              :current-background-path="currentBackgroundPath"
              :current-background-url="currentBackgroundUrl"
              :current-background-predefined-id="currentBackgroundPredefinedId"
              :preview-image="previewImage"
              :preview-error="previewError"
              :predefined-backgrounds="predefinedBackgrounds"
              :predefined-backgrounds-load-error="predefinedBackgroundsLoadError"
              :user-backgrounds="userBackgrounds"
              :is-loading-user-backgrounds="isLoadingUserBackgrounds"
              :user-backgrounds-load-error="userBackgroundsLoadError"
              :favorite-background-id="favoriteBackgroundId"
              :image-thumbnails="imageThumbnails"
              :is-generating-preview="isGeneratingPreview"
              :is-loading-predefined-backgrounds="isLoadingPredefinedBackgrounds"
              :folder-contents="folderContents"
              :is-processing="isProcessing"
              :previous-generated-images="previousGeneratedImages"
              :is-discogs-authenticated="isDiscogsAuthenticated"
              :discogs-error="discogsError"
              :discogs-search-query="discogsSearchQuery"
              :discogs-search-results="discogsSearchResults"
              :is-searching-discogs="isSearchingDiscogs"
              :discogs-images="discogsImages"
              :is-loading-discogs-images="isLoadingDiscogsImages"
              :has-selected-image="hasSelectedImage"
              :is-image-editor-open="isImageEditorOpen"
              :editing-image-src="editingImageSrc"
              @update:current-image-style="currentImageStyle = $event"
              @update:current-fit-mode="currentFitMode = $event"
              @update:current-image-url="currentImageUrl = $event"
              @update:current-background-url="currentBackgroundUrl = $event"
              @select-image-file="selectImageFile"
              @select-image-from-folder="selectImageFromFolder"
              @select-previous-generated-image="selectPreviousGeneratedImage"
              @select-background-file="selectBackgroundFile"
              @set-background-from-url="setBackgroundFromUrl"
              @set-background-predefined="setBackgroundPredefined"
              @set-favorite-background="setFavoriteBackground"
              @import-background="importBackground"
              @authenticate-discogs="discogs.authenticate"
              @update:discogs-search-query="setDiscogsSearchQuery"
              @discogs-search-now="searchDiscogsReleasesForArt"
              @select-discogs-release-for-image="selectDiscogsReleaseForImage"
              @select-discogs-image="setImageUrl"
              @apply-image-from-url="applyImageFromUrl"
              @open-image-editor="openImageEditor"
              @close-image-editor="closeImageEditor"
              @handle-edited-image="handleEditedImage"
            />
            <div
              v-if="!editingGroup && (hasPreviousTrack || hasNextTrack) && selectedAudioIndex !== null"
              class="flex items-center justify-between gap-4 pt-4 border-t border-border"
            >
              <Button
                v-if="hasPreviousTrack"
                variant="outline"
                size="sm"
                :disabled="isProcessing"
                @click="selectAudioTrack(selectedAudioIndex - 1)"
              >
                <ChevronLeft class="h-4 w-4 mr-1" />
                Previous track
              </Button>
              <span v-else />
              <Button
                v-if="hasNextTrack"
                variant="outline"
                size="sm"
                :disabled="isProcessing"
                @click="selectAudioTrack(selectedAudioIndex + 1)"
              >
                Next track
                <ChevronRight class="h-4 w-4 ml-1" />
              </Button>
            </div>
          </div>
        </template>

        <template #empty-state>
          <EmptyState
            icon="music"
            message="Select an audio track to assign an image"
          />
        </template>
      </TwoPanelLayout>

      <!-- Audio Options -->
      <Card class="p-6 border-2">
        <h3 class="text-lg font-semibold mb-4">Audio Options</h3>
        <AudioOptions
          :normalize-audio="normalizeAudio"
          :high-pass-filter="highPassFilter"
          :disabled="isProcessing"
          @update:normalize-audio="setNormalizeAudio"
          @update:high-pass-filter="setHighPassFilter"
        />
      </Card>

      <!-- Continue Button -->
      <div class="flex justify-end">
        <Button
          @click="currentStep = 'metadata'"
          :disabled="!canProceedToMetadata"
          size="lg"
        >
          Continue to Metadata
          <ChevronRight class="h-4 w-4 ml-2" />
        </Button>
      </div>
    </div>

    <!-- Step 3: Metadata Editing -->
    <div v-if="currentStep === 'metadata'" class="space-y-6">
      <TwoPanelLayout
        left-title="Videos"
        right-title="Video Metadata"
        :items-count="audioTracks.length"
        :selected-index="selectedAudioIndex"
      >
        <template #left-icon>
          <FileVideo class="h-5 w-5" />
        </template>

        <template #left-panel>
          <div class="flex flex-col h-full min-h-0">
            <div v-if="audioTracks.length === 0" class="flex-1 flex items-center justify-center">
              <EmptyState
                icon="video"
                message="No videos"
                hint="Select audio files first"
              />
            </div>

            <ReleaseTrackList
              v-else
              :tracks="audioTracks"
              :groups="releases.groups.value"
              :selected-index="selectedAudioIndex"
              :selected-group-id="editingGroup?.id ?? null"
              @select-group="selectGroup"
              :status="videoStatus"
              :disabled="isProcessing"
              @select="selectAudioTrack"
              @remove="removeAudioTrack"
              @group="groupTracks"
              @leave="releases.leave"
              @ungroup="releases.ungroup"
            >
              <template #default="{ track }">
                <span class="text-sm font-medium truncate block">
                  {{ videoMetadata.get(track.path)?.title || "Untitled" }}
                </span>
                <span v-if="videoMetadata.get(track.path)?.youtubeVideoId" class="text-xs text-muted-foreground">
                  On YouTube
                </span>
              </template>
            </ReleaseTrackList>
          </div>
        </template>

        <template #right-panel>
          <div v-if="selectedVideoMetadata" ref="rightPanelStartRef" class="space-y-6">
            <Callout v-if="editingGroup" variant="info">
              <strong>{{ editingGroup.name }}</strong>: what you set here applies to its
              {{ editingGroup.trackPaths.length }} tracks, except where a track was changed. Titles stay per track.
            </Callout>
            <VideoMetadataEditor
              :metadata="selectedVideoMetadata"
              :is-processing="isProcessing"
              :video-path="selectedVideoMetadata.videoPath"
              :show-video-preview="!editingGroup && !!selectedVideoMetadata.videoPath"
              :editing-release="!!editingGroup"
              :playlists="youtube.playlists.value"
              :changed-fields="changedFields"
              :link-release="linkReleaseToSelection()"
              @update:metadata="updateVideoMetadata"
              @apply-template="applyDescriptionTemplate"
              @use-release="useReleaseValue"
            />

            <!-- Navigation -->
            <div
              v-if="!editingGroup && (hasPreviousTrack || hasNextTrack) && selectedAudioIndex !== null"
              class="flex items-center justify-between gap-4 pt-4 border-t border-border"
            >
              <Button
                v-if="hasPreviousTrack"
                variant="outline"
                size="sm"
                :disabled="isProcessing"
                @click="selectAudioTrack(selectedAudioIndex - 1)"
              >
                <ChevronLeft class="h-4 w-4 mr-1" />
                Previous video
              </Button>
              <span v-else />
              <Button
                v-if="hasNextTrack"
                variant="outline"
                size="sm"
                :disabled="isProcessing"
                @click="selectAudioTrack(selectedAudioIndex + 1)"
              >
                Next video
                <ChevronRight class="h-4 w-4 ml-1" />
              </Button>
            </div>
          </div>
        </template>

        <template #empty-state>
          <EmptyState
            icon="video"
            message="Select a video to edit metadata"
          />
        </template>
      </TwoPanelLayout>

      <!-- Continue Button -->
      <div class="flex items-center justify-end gap-4">
        <p v-if="uploadProblem" role="alert" class="text-sm text-amber-300">{{ uploadProblem }}</p>
        <Button
          @click="currentStep = 'options'"
          :disabled="!canProceedToOptions"
          size="lg"
        >
          Continue to Options
          <ChevronRight class="h-4 w-4 ml-2" />
        </Button>
      </div>
    </div>

    <!-- Step 4: Options -->
    <div v-if="currentStep === 'options'" class="space-y-6">
      <UnifiedUploadOptionsStep
        :save-videos-locally="saveVideosLocally"
        :output-folder="outputFolder"
        :is-processing="isProcessing"
        :is-output-folder-loading="isSelectingOutputFolder"
        :export-normalized-audio="exportNormalizedAudio"
        :normalize-audio="normalizeAudio"
        :audio-export-folder-value="audioExportFolder.outputFolder.value"
        :is-audio-export-folder-loading="audioExportFolder.isLoading"
        :is-you-tube-authenticated="youtube.isAuthenticated.value"
        :can-create-and-upload="canCreateAndUpload"
        :audio-tracks-count="pendingTracks.length"
        :problem="uploadProblem"
        :waits-for-run="mustWait"
        @update:save-videos-locally="setSaveVideosLocally"
        @update:export-normalized-audio="setExportNormalizedAudio"
        @select-output-folder="handleSelectOutputFolder"
        @clear-output-folder="handleClearOutputFolder"
        @select-audio-export-folder="handleSelectAudioExportFolder"
        @clear-audio-export-folder="handleClearAudioExportFolder"
        @create-and-upload="handleCreateAndUpload"
      />
    </div>

    <!-- Step 5: Progress -->
    <div
      ref="progressSectionRef"
      v-if="currentStep === 'processing'"
      class="space-y-4"
    >
      <PipelineProgress
        title="Processing pipeline"
        :phases="unifiedPipeline.phases"
        :items-by-phase="unifiedPipeline.itemsByPhase"
        :show-item-progress="true"
        :on-cancel-phase="cancelOperation"
        :on-cancel-item="cancelItem"
      />
      <Button v-if="!isProcessing" variant="outline" @click="currentStep = 'options'">
        <ChevronLeft class="h-4 w-4 mr-1" />
        Back to options
      </Button>
    </div>

    <!-- Status Messages -->
    <StatusAlert v-if="error" type="error" :message="error" />
    <StatusAlert v-if="success" type="success" :message="success" :auto-dismiss="true" />

    <!-- Modals -->
    <Modal :open="showConnectModal" @close="showConnectModal = false">
      <div class="space-y-4">
        <h3 class="text-lg font-semibold">YouTube Connection Required</h3>
        <p class="text-sm text-muted-foreground">
          Connect your YouTube account to upload these videos.
        </p>
        <div class="flex justify-end gap-2">
          <Button @click="showConnectModal = false" variant="outline">Cancel</Button>
          <Button @click="connectYouTubeAndProceed" variant="default">
            <Unlock class="h-4 w-4 mr-2" />
            Connect & Continue
          </Button>
        </div>
      </div>
    </Modal>

    <!-- Bottom Navigation -->
    <BottomNavigation @back-to-menu="handleBack" />
  </PageContainer>
</template>
