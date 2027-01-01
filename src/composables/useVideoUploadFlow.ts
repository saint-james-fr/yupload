import { ref, computed, watch, onMounted, nextTick } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";
import { withTimeout, FOLDER_LIST_TIMEOUT_MS } from "../lib/tauri-timeout";
import type {
  DiscogsRelease,
  FolderContents,
  PipelineItem,
  PipelinePhase,
  VideoMetadataItem,
  VideoUploadMetadata,
} from "../types";
import { withDescriptionOf } from "../lib/creation-helpers";
import { DEFAULT_PRIVACY, MAX_FILES, VIDEO_EXTENSIONS } from "../lib/constants";
import { FOLDERS, folderFor, folderOf } from "../lib/folders";
import { getFileName } from "../lib/path-utils";
import { CANCELLED, metadataProblem, phaseStatus, pipelineItems, SESSION_EXPIRED, uploadingLabel } from "../lib/uploads";
import { usePreferences } from "./usePreferences";
import { useYouTube } from "./useYouTube";
import { useYouTubeUploads } from "./useYouTubeUploads";
import { useDescriptionTemplate } from "./useDescriptionTemplate";
import { useVideoThumbnails } from "./useVideoThumbnails";
import { useNotifications } from "./useNotifications";

/** What one click copies from the selected video to all the others. */
const COPIED = {
  description: withDescriptionOf,
  tags: (from: VideoUploadMetadata, to: VideoUploadMetadata) => ({ ...to, tags: [...from.tags] }),
  category: (from: VideoUploadMetadata, to: VideoUploadMetadata) => ({ ...to, categoryId: from.categoryId }),
  privacy: (from: VideoUploadMetadata, to: VideoUploadMetadata) => ({
    ...to,
    privacyStatus: from.privacyStatus,
    publishAt: from.publishAt,
  }),
};
export type CopiedField = keyof typeof COPIED;

export function useVideoUploadFlow() {
  const { preferences, loadPreferences, updatePreferences } = usePreferences();
  const youtube = useYouTube();
  const { linkRelease, templateDescription } = useDescriptionTemplate();
  const {
    generate: generateVideoThumbnail,
    get: getVideoThumbnail,
    clear: clearVideoThumbnails,
  } = useVideoThumbnails();
  const { notify } = useNotifications();

  const videos = ref<VideoUploadMetadata[]>([]);
  const selectedVideoIndex = ref<number | null>(null);
  const selectedFolder = ref<string | null>(null);
  const isUploading = ref(false);
  const error = ref<string | null>(null);
  const success = ref<string | null>(null);
  const isCancelled = ref(false);
  /** The field just copied to every video, while the button says so. */
  const appliedToAll = ref<CopiedField | null>(null);
  const isLoadingVideos = ref(false);
  const isLoadingFolder = ref(false);
  const pendingRelease = ref<DiscogsRelease | null>(null);
  /** The video the pending release was chosen for. */
  const pendingReleaseSource = ref<string | null>(null);
  const selectedVideosForLinking = ref<Set<number>>(new Set());
  const noVideosFoundModalOpen = ref(false);
  const forcePrivateUploads = ref(false);
  const rightPanelStartRef = ref<HTMLElement | null>(null);
  const progressSectionRef = ref<HTMLElement | null>(null);

  const uploads = useYouTubeUploads({
    published: (source, video) => {
      const index = videos.value.findIndex((v) => v.videoPath === source);
      if (index !== -1) videos.value[index] = { ...videos.value[index], ...video };
    },
    sessionExpired: () => {
      youtube.isAuthenticated.value = false;
      youtube.error.value = SESSION_EXPIRED;
    },
  });
  const uploadProgress = uploads.progress;

  const selectedVideo = computed(() =>
    selectedVideoIndex.value === null ? null : (videos.value[selectedVideoIndex.value] ?? null),
  );

  /** What is left to send: a video already on YouTube is never sent twice. */
  const pendingVideos = computed(() =>
    videos.value
      .map((video, index) => ({ index, source: video.videoPath, videoPath: video.videoPath, metadata: video }))
      .filter(({ metadata }) => !metadata.youtubeVideoId),
  );

  /** Why the upload cannot start, if a video has a value YouTube refuses. */
  const uploadProblem = computed(() => {
    for (const { metadata, videoPath } of pendingVideos.value) {
      const problem = metadataProblem(metadata);
      if (problem) return `“${metadata.title.trim() || getFileName(videoPath)}” ${problem}.`;
    }
    return null;
  });

  const canUpload = computed(
    () =>
      pendingVideos.value.length > 0 && !isUploading.value && youtube.isAuthenticated.value && !uploadProblem.value,
  );

  const videoStatus = (video: VideoUploadMetadata): "success" | "warning" | "muted" => {
    if (!video.title.trim()) return "muted";
    return metadataProblem(video) || !video.description.trim() ? "warning" : "success";
  };

  const hasPreviousVideo = computed(() => (selectedVideoIndex.value ?? 0) > 0);
  const hasNextVideo = computed(
    () => selectedVideoIndex.value !== null && selectedVideoIndex.value < videos.value.length - 1,
  );

  const otherVideos = computed(() =>
    videos.value
      .map((video, index) => ({ video, index }))
      .filter(({ video }) => video.videoPath !== pendingReleaseSource.value),
  );

  const uploadPipeline = computed(() => {
    const progress = [...uploadProgress.value.values()];
    const total = progress.length;
    const status = isCancelled.value ? "cancelled" : phaseStatus(progress);
    const phases: PipelinePhase[] = [
      {
        id: "upload",
        label: "Upload to YouTube",
        description: total === 0 ? "Preparing…" : uploadingLabel(status, total),
        status,
        total,
        completed: progress.filter((p) => p.status === "completed").length,
      },
    ];
    const upload = pipelineItems(
      uploadProgress.value,
      () => "Uploading…",
      (index) => {
        const video = videos.value[index];
        return {
          name: video?.title || `Video ${index + 1}`,
          thumbnailUrl: (video && getVideoThumbnail(video.videoPath)) ?? undefined,
        };
      },
    );
    const itemsByPhase: Record<string, PipelineItem[]> = total > 0 ? { upload } : {};
    return { phases, itemsByPhase };
  });

  const scrollTo = (target: typeof rightPanelStartRef) =>
    nextTick(() => target.value?.scrollIntoView({ behavior: "smooth", block: "start" }));
  watch(selectedVideoIndex, () => scrollTo(rightPanelStartRef));
  watch(isUploading, (uploading) => {
    if (uploading) scrollTo(progressSectionRef);
  });

  watch(
    [forcePrivateUploads, selectedVideo],
    ([forced, video]) => {
      if (forced && video && video.privacyStatus !== "private") updateVideo("privacyStatus", "private");
    },
    { immediate: true },
  );

  const createDefaultVideo = (videoPath: string): VideoUploadMetadata => {
    const prefs = preferences.value.preferences;
    return {
      videoPath,
      title: getFileName(videoPath).replace(/\.[^/.]+$/, "") || "Untitled",
      description: "",
      tags: [],
      categoryId: prefs?.default_category_id ?? "10",
      privacyStatus: forcePrivateUploads.value
        ? "private"
        : ((prefs?.default_privacy_status as VideoMetadataItem["privacyStatus"]) ?? DEFAULT_PRIVACY),
      selfDeclaredMadeForKids: false,
      publishAt: null,
      playlistId: prefs?.default_playlist_id ?? null,
      discogsReleaseId: null,
      discogsRelease: null,
    };
  };

  /** Adds the files that are not in the list yet: each one is uploaded once. */
  const addVideos = async (paths: string[]) => {
    error.value = null;
    await loadPreferences();
    const known = new Set(videos.value.map((v) => v.videoPath));
    const added = [...new Set(paths)].filter((path) => !known.has(path));
    if (added.length === 0) return;
    if (known.size + added.length > MAX_FILES) {
      error.value = `Cannot select more than ${MAX_FILES} videos. You already have ${known.size} video(s) selected, and you're trying to add ${added.length} more.`;
      return;
    }
    videos.value = [...videos.value, ...added.map(createDefaultVideo)];
    if (selectedVideoIndex.value === null) await selectVideo(videos.value.length - added.length);
  };

  const selectVideos = async () => {
    try {
      isLoadingVideos.value = true;
      error.value = null;
      const paths = await open({
        multiple: true,
        filters: [{ name: "Video", extensions: VIDEO_EXTENSIONS }],
        defaultPath: folderFor(FOLDERS.videoSource, preferences.value.preferences),
      });
      if (paths?.length) {
        updatePreferences({ last_upload_source: folderOf(paths[0]) });
        await addVideos(paths);
      }
    } catch (err) {
      error.value = `Failed to select videos: ${err}`;
    } finally {
      isLoadingVideos.value = false;
    }
  };

  const selectFolder = async () => {
    try {
      isLoadingFolder.value = true;
      error.value = null;
      const folderPath = await open({
        directory: true,
        multiple: false,
        // The files of its subfolders are listed too, and their preview needs the same access.
        recursive: true,
        defaultPath: folderFor(FOLDERS.videoSource, preferences.value.preferences),
      });
      if (!folderPath) return;
      updatePreferences({ last_upload_source: folderPath });
      const contents = await withTimeout(
        invoke<FolderContents>("list_folder_contents", { folderPath }),
        FOLDER_LIST_TIMEOUT_MS,
        "Loading folder timed out",
      );
      if (contents.videos.length === 0) {
        noVideosFoundModalOpen.value = true;
        return;
      }
      selectedFolder.value = folderPath;
      await addVideos(contents.videos.map((v) => v.path));
    } catch (err) {
      error.value = `Failed to load the folder: ${err}`;
    } finally {
      isLoadingFolder.value = false;
    }
  };

  const selectVideo = async (index: number) => {
    selectedVideoIndex.value = index;
    const video = videos.value[index];
    if (video) await generateVideoThumbnail(video.videoPath);
  };

  const removeVideo = (index: number) => {
    videos.value.splice(index, 1);
    // The videos after it move up, and their progress with them.
    uploadProgress.value = new Map(
      [...uploadProgress.value].filter(([i]) => i !== index).map(([i, p]) => [i > index ? i - 1 : i, p]),
    );
    const selected = selectedVideoIndex.value;
    if (selected === null || selected < index) return;
    if (videos.value.length === 0) selectedVideoIndex.value = null;
    else if (selected > index) selectedVideoIndex.value = selected - 1;
    else selectedVideoIndex.value = Math.min(index, videos.value.length - 1);
  };

  const updateVideo = (field: keyof VideoMetadataItem, value: unknown) => {
    const index = selectedVideoIndex.value;
    if (index !== null && videos.value[index]) videos.value[index] = { ...videos.value[index], [field]: value };
  };

  const uploadVideos = async () => {
    if (!canUpload.value) return null;
    const sent = pendingVideos.value.map((upload) => ({ ...upload, metadata: { ...upload.metadata } }));
    isUploading.value = true;
    isCancelled.value = false;
    error.value = null;
    success.value = null;
    uploads.historyError.value = null;
    uploadProgress.value = new Map(
      sent.map(({ index }) => [index, { progress: 0, message: "Waiting...", status: "pending" }]),
    );
    sent.forEach(({ videoPath }) => void generateVideoThumbnail(videoPath));

    const tell = async (title: string, body: string) => {
      if (preferences.value.preferences?.notify_on_upload_complete) await notify(title, body);
    };
    try {
      const { successful, failed } = await uploads.send(sent, forcePrivateUploads.value);
      if (isCancelled.value) {
        error.value = `Upload cancelled. ${successful.length} video(s) had already been uploaded.`;
        return null;
      }
      const problems = [
        ...failed.map(([path, reason]) => `${getFileName(path)}: ${reason}`),
        ...successful.flatMap((v) => (v.warning ? [v.warning] : [])),
        ...(uploads.historyError.value ? [uploads.historyError.value] : []),
      ];
      if (problems.length === 0) {
        const summary = `Successfully uploaded ${successful.length} video(s)!`;
        success.value = summary;
        await tell("Upload complete", summary);
        return { from: "upload" as const, title: "Upload complete", summary };
      }
      const summary = `Uploaded ${successful.length} video(s), ${failed.length} failed`;
      if (successful.length > 0) success.value = summary;
      error.value = problems.join("\n");
      await tell(failed.length > 0 ? "Upload finished with errors" : "Upload complete", `${summary}.`);
    } catch (err) {
      if (isCancelled.value || /cancelled/i.test(String(err))) {
        isCancelled.value = true;
        error.value = "Upload cancelled";
      } else {
        error.value = `Failed to upload videos: ${err}`;
        await tell("Upload failed", String(err));
      }
    } finally {
      isUploading.value = false;
    }
    return null;
  };

  const cancelOperation = async (phaseId: string) => {
    if (phaseId !== "upload" || !isUploading.value) return;
    isCancelled.value = true;
    uploadProgress.value.forEach((p) => {
      if (p.status === "pending") Object.assign(p, { status: "failed", message: CANCELLED });
    });
    // isUploading stays true until uploadVideos returns, so the same videos cannot be sent twice.
    error.value = "Cancelling. If the upload in progress was sending its last part, that video may still be published.";
    try {
      await invoke("cancel_operation", { operationType: "youtube_upload" });
    } catch (err) {
      console.warn("Nothing left to cancel:", err);
    }
  };

  const cancelItem = async (phaseId: string, itemId: string | number) => {
    if (phaseId !== "upload") return;
    try {
      await uploads.cancel(Number(itemId));
    } catch (err) {
      error.value = `Failed to cancel item: ${err}`;
    }
  };

  const clearSource = () => {
    if (isUploading.value) return;
    videos.value = [];
    selectedVideoIndex.value = null;
    selectedFolder.value = null;
    uploadProgress.value = new Map();
    clearVideoThumbnails();
    error.value = null;
    success.value = null;
  };

  const applyDescriptionTemplate = () => {
    const description = selectedVideo.value && templateDescription(selectedVideo.value);
    if (description) updateVideo("description", description);
  };

  const applyToAll = (field: CopiedField) => {
    const source = selectedVideo.value;
    if (!source) return;
    videos.value = videos.value.map((video) => (video === source ? video : COPIED[field](source, video)));
    appliedToAll.value = field;
    setTimeout(() => {
      if (appliedToAll.value === field) appliedToAll.value = null;
    }, 2000);
  };

  /** Links a release to one video, then offers the others. */
  const linkReleaseTo = (videoPath: string) => (release: DiscogsRelease) => {
    const index = videos.value.findIndex((v) => v.videoPath === videoPath);
    if (index === -1) return;
    videos.value[index] = { ...videos.value[index], ...linkRelease(release, videos.value[index]) };
    if (videos.value.length > 1) {
      pendingRelease.value = release;
      pendingReleaseSource.value = videoPath;
      selectedVideosForLinking.value = new Set();
    }
  };

  const applyReleaseToSelectedVideos = () => {
    const release = pendingRelease.value;
    if (!release) return;
    videos.value = videos.value.map((video, index) =>
      selectedVideosForLinking.value.has(index) ? { ...video, ...linkRelease(release, video) } : video,
    );
    cancelLinkToOtherVideos();
  };

  const cancelLinkToOtherVideos = () => {
    pendingRelease.value = null;
    pendingReleaseSource.value = null;
    selectedVideosForLinking.value = new Set();
  };

  const toggleVideoForLinking = (index: number) => {
    const chosen = selectedVideosForLinking.value;
    if (!chosen.delete(index)) chosen.add(index);
  };

  const dismissNoVideosModal = () => {
    noVideosFoundModalOpen.value = false;
  };

  onMounted(async () => {
    await loadPreferences();
    await youtube.checkAuthStatus();
    await youtube.loadPlaylists();
  });

  return {
    videos,
    selectedVideoIndex,
    selectedFolder,
    isUploading,
    uploadProgress,
    error,
    success,
    appliedToAll,
    isLoadingVideos,
    isLoadingFolder,
    pendingRelease,
    selectedVideosForLinking,
    noVideosFoundModalOpen,
    forcePrivateUploads,
    playlists: youtube.playlists,
    rightPanelStartRef,
    progressSectionRef,
    selectedVideo,
    pendingVideos,
    isAuthenticated: youtube.isAuthenticated,
    oauthError: youtube.error,
    uploadProblem,
    canUpload,
    videoStatus,
    hasPreviousVideo,
    hasNextVideo,
    otherVideos,
    uploadPipeline,
    selectVideos,
    addVideos,
    selectFolder,
    selectVideo,
    removeVideo,
    updateVideo,
    uploadVideos,
    cancelOperation,
    cancelItem,
    clearSource,
    applyDescriptionTemplate,
    applyToAll,
    linkReleaseTo,
    applyReleaseToSelectedVideos,
    cancelLinkToOtherVideos,
    dismissNoVideosModal,
    toggleVideoForLinking,
    getVideoThumbnail,
  };
}
