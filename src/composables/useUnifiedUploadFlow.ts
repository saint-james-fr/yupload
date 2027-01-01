import { ref, computed, watch, onMounted } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";
import { withTimeout, FOLDER_LIST_TIMEOUT_MS, THUMBNAIL_TIMEOUT_MS } from "../lib/tauri-timeout";
import type {
  AudioImagePair,
  AudioMetadata,
  BulkVideoRequest,
  BulkVideoResult,
  DiscogsImage,
  DiscogsRelease,
  DiscogsSearchResult,
  FolderContents,
  PipelineItem,
  PipelinePhase,
  StepStatus,
  UnifiedVideoMetadata,
} from "../types";
import { AUDIO_EXTENSIONS, DEFAULT_PRIVACY, MAX_FILES } from "../lib/constants";
import { hasImage, newPair, toImageInput } from "../lib/creation-helpers";
import { useBackendEvents } from "../lib/events";
import { FOLDERS, folderFor, folderOf } from "../lib/folders";
import { getFileName } from "../lib/path-utils";
import {
  CANCELLED,
  isSessionExpired,
  metadataProblem,
  phaseStatus,
  pipelineItems,
  uploadingLabel,
  SESSION_EXPIRED,
  type Progress,
} from "../lib/uploads";
import { usePreferences } from "./usePreferences";
import { useYouTube } from "./useYouTube";
import { useYouTubeUploads, type Upload } from "./useYouTubeUploads";
import { useDiscogs } from "./useDiscogs";
import { useDescriptionTemplate } from "./useDescriptionTemplate";
import { useNotifications } from "./useNotifications";
import { useOutputFolder } from "./useOutputFolder";
import { METADATA_FIELDS, releaseFieldOf, useReleaseGroups, type ReleaseField } from "./useReleaseGroups";
import { useTrackImages, type AudioTrack } from "./useTrackImages";

/** A track as it was when the run started: later edits change neither the video nor the history. */
type RunItem = {
  index: number;
  path: string;
  pair: AudioImagePair;
  metadata: UnifiedVideoMetadata;
  file?: string;
  cancelled?: boolean;
};

export function useUnifiedUploadFlow() {
  const { preferences, loadPreferences, updatePreferences } = usePreferences();
  const youtube = useYouTube();
  const discogs = useDiscogs();
  const { linkRelease, templateDescription } = useDescriptionTemplate();
  const audioExportFolder = useOutputFolder(FOLDERS.exportedAudio);
  const { notify } = useNotifications();

  const audioTracks = ref<AudioTrack[]>([]);
  const audioImagePairs = ref<Map<string, AudioImagePair>>(new Map());
  const videoMetadata = ref<Map<string, UnifiedVideoMetadata>>(new Map());
  const releases = useReleaseGroups(audioImagePairs, videoMetadata);

  const selectedFolder = ref<string | null>(null);
  const folderContents = ref<FolderContents | null>(null);
  const imageThumbnails = ref<Map<string, string>>(new Map());
  const isLoadingFolder = ref(false);
  const isLoadingFiles = ref(false);
  const noFilesFoundModalOpen = ref(false);

  const selectedAudioIndex = ref<number | null>(null);
  /** Set while the release itself is edited; `selectedAudioIndex` then points at its first track. */
  const editingGroupId = ref<number | null>(null);

  const currentStep = ref<"source" | "images" | "metadata" | "options" | "processing">("source");
  const error = ref<string | null>(null);
  const success = ref<string | null>(null);

  const saveVideosLocally = ref(false);
  const outputFolder = ref<string | null>(null);
  const normalizeAudio = ref(false);
  const highPassFilter = ref(false);
  const exportNormalizedAudio = ref(false);

  const selectedAudio = computed(() =>
    selectedAudioIndex.value === null ? null : (audioTracks.value[selectedAudioIndex.value] ?? null),
  );
  const editingGroup = computed(() => releases.groups.value.find((g) => g.id === editingGroupId.value) ?? null);
  const selectedVideoMetadata = computed<UnifiedVideoMetadata | null>(() => {
    const metadata = selectedAudio.value && videoMetadata.value.get(selectedAudio.value.path);
    const group = editingGroup.value;
    if (!metadata || !group) return metadata || null;
    const { image: _, ...shared } = group.shared;
    return Object.assign({}, metadata, ...Object.values(shared), { title: group.name });
  });

  const images = useTrackImages({
    tracks: audioTracks,
    pairs: audioImagePairs,
    releases,
    selected: selectedAudio,
    editingGroup,
    error,
  });

  /** The saved settings are in: a batch filled earlier would miss its defaults. */
  const ready = loadPreferences().then(async () => {
    const prefs = preferences.value.preferences;
    outputFolder.value = folderFor(FOLDERS.videoOutput, prefs) ?? null;
    normalizeAudio.value = prefs?.default_normalize_for_creation ?? false;
    highPassFilter.value = prefs?.default_high_pass_when_normalizing ?? false;
    saveVideosLocally.value = prefs?.default_save_videos_locally ?? false;
    await audioExportFolder.loadFromPreferences();
  });
  onMounted(async () => {
    await ready;
    await youtube.checkAuthStatus();
    await discogs.checkAuthStatus();
    await youtube.loadPlaylists();
  });

  // Tracks

  const getPairStatus = (path: string) => {
    const pair = audioImagePairs.value.get(path);
    return pair && hasImage(pair) ? "assigned" : "unassigned";
  };

  /** Tracks still to do: one that is already on YouTube is never sent twice. */
  const pendingTracks = computed(() =>
    audioTracks.value.filter((track) => !videoMetadata.value.get(track.path)?.youtubeVideoId),
  );
  /** Why the upload cannot start, if a track has a value YouTube refuses. */
  const uploadProblem = computed(() => {
    for (const track of pendingTracks.value) {
      const metadata = videoMetadata.value.get(track.path);
      const problem = metadata && metadataProblem(metadata);
      if (problem) return `“${metadata.title.trim() || track.name}” ${problem}.`;
    }
    return null;
  });

  const canProceedToImages = computed(() => audioTracks.value.length > 0);
  const canProceedToMetadata = computed(
    () => canProceedToImages.value && audioTracks.value.every((track) => getPairStatus(track.path) === "assigned"),
  );
  const canProceedToOptions = computed(() => canProceedToImages.value && !uploadProblem.value);
  const canCreateAndUpload = computed(
    () =>
      pendingTracks.value.length > 0 &&
      !uploadProblem.value &&
      youtube.isAuthenticated.value &&
      !(saveVideosLocally.value && !outputFolder.value) &&
      !(exportNormalizedAudio.value && normalizeAudio.value && !audioExportFolder.outputFolder.value) &&
      !isProcessing.value &&
      !isRunActive.value,
  );

  const defaultMetadata = ({ path, name, metadata }: AudioTrack): UnifiedVideoMetadata => {
    const prefs = preferences.value.preferences;
    return {
      audioPath: path,
      videoPath: null,
      title:
        [metadata?.artist, metadata?.title].filter(Boolean).join(" - ") || name.replace(/\.[^/.]+$/, "") || "Untitled",
      description: "",
      tags: [],
      categoryId: prefs?.default_category_id ?? "10",
      privacyStatus: (prefs?.default_privacy_status as UnifiedVideoMetadata["privacyStatus"]) ?? DEFAULT_PRIVACY,
      selfDeclaredMadeForKids: false,
      publishAt: null,
      playlistId: prefs?.default_playlist_id ?? null,
      discogsReleaseId: null,
      discogsRelease: null,
    };
  };

  /** Groups tracks by hand, named after the first album tag among them. */
  const groupTracks = (paths: string[]) => {
    const album = audioTracks.value.find((t) => paths.includes(t.path) && t.metadata?.album)?.metadata?.album;
    releases.group(paths, album?.trim());
  };

  const readTrack = async (path: string): Promise<AudioTrack> => {
    const metadata = await invoke<AudioMetadata>("get_audio_metadata", { audioPath: path }).catch((err) => {
      console.warn(`Failed to extract metadata for ${path}:`, err);
      return null;
    });
    return { path, name: getFileName(path), metadata };
  };

  /** Adds the files that are not in the list yet: each one makes one video. */
  const addAudioFiles = async (files: string[]) => {
    error.value = null;
    await ready;
    const isNew = (path: string) => !audioTracks.value.some((track) => track.path === path);
    const paths = [...new Set(files)].filter(isNew);
    if (paths.length === 0) return;
    const count = audioTracks.value.length;
    if (count + paths.length > MAX_FILES) {
      error.value = `Cannot select more than ${MAX_FILES} audio files. You already have ${count} file(s) selected, and you're trying to add ${paths.length} more.`;
      return;
    }
    // Two additions can overlap while the tags are read.
    const added = (await Promise.all(paths.map(readTrack))).filter((track) => isNew(track.path));
    for (const track of added) {
      audioImagePairs.value.set(track.path, newPair(track, preferences.value.preferences));
      videoMetadata.value.set(track.path, defaultMetadata(track));
    }
    audioTracks.value = [...audioTracks.value, ...added];
    releases.groupByAlbum(audioTracks.value);
    if (added.length > 0) selectAudioTrack(audioTracks.value.length - added.length);
    if (currentStep.value === "source") currentStep.value = "images";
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
      if (paths?.length) {
        updatePreferences({ last_audio_source: folderOf(paths[0]) });
        await addAudioFiles(paths);
      }
    } catch (err) {
      error.value = `Failed to select audio files: ${err}`;
    } finally {
      isLoadingFiles.value = false;
    }
  };

  const loadImageThumbnails = async (contents: FolderContents) => {
    for (const { path } of contents.images) {
      if (folderContents.value !== contents) return;
      if (imageThumbnails.value.has(path)) continue;
      try {
        const thumbnail = await withTimeout(
          invoke<string>("generate_image_thumbnail", { imagePath: path, size: 384 }),
          THUMBNAIL_TIMEOUT_MS,
          "Loading image thumbnail timed out",
        );
        imageThumbnails.value.set(path, thumbnail);
      } catch (err) {
        console.error(`Failed to generate thumbnail for ${path}:`, err);
      }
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
        defaultPath: folderFor(FOLDERS.audioSource, preferences.value.preferences),
      });
      if (!folderPath) return;
      updatePreferences({ last_audio_source: folderPath });
      const contents = await withTimeout(
        invoke<FolderContents>("list_folder_contents", { folderPath }),
        FOLDER_LIST_TIMEOUT_MS,
        "Loading folder timed out",
      );
      if (contents.audios.length === 0) {
        noFilesFoundModalOpen.value = true;
        return;
      }
      await addAudioFiles(contents.audios.map((audio) => audio.path));
      if (error.value) return;
      selectedFolder.value = folderPath;
      folderContents.value = contents;
      void loadImageThumbnails(folderContents.value);
    } catch (err) {
      error.value = `Failed to load the folder: ${err}`;
    } finally {
      isLoadingFolder.value = false;
    }
  };

  const dismissNoFilesModal = () => {
    noFilesFoundModalOpen.value = false;
  };

  const selectAudioTrack = (index: number) => {
    editingGroupId.value = null;
    selectedAudioIndex.value = index;
  };
  const selectGroup = (id: number) => {
    const group = releases.groups.value.find((g) => g.id === id);
    if (!group) return;
    editingGroupId.value = id;
    selectedAudioIndex.value = audioTracks.value.findIndex((t) => group.trackPaths.includes(t.path));
  };
  // The edited release was ungrouped or emptied: go back to its track.
  watch(editingGroup, (group) => {
    if (!group) editingGroupId.value = null;
  });

  const removeAudioTrack = (index: number) => {
    const track = audioTracks.value[index];
    if (!track) return;
    if (audioTracks.value.length === 1) {
      clearSource();
      return;
    }
    releases.leave([track.path]);
    audioImagePairs.value.delete(track.path);
    videoMetadata.value.delete(track.path);
    audioTracks.value.splice(index, 1);
    const selected = selectedAudioIndex.value;
    if (selected === index) selectAudioTrack(Math.min(index, audioTracks.value.length - 1));
    else if (selected !== null && selected > index) selectedAudioIndex.value = selected - 1;
  };

  /** Empties the batch. The options stay: they are about the output, not about the files. */
  const clearSource = () => {
    if (isProcessing.value) return;
    audioTracks.value = [];
    audioImagePairs.value.clear();
    videoMetadata.value.clear();
    releases.clear();
    editingGroupId.value = null;
    selectedAudioIndex.value = null;
    selectedFolder.value = null;
    folderContents.value = null;
    imageThumbnails.value.clear();
    images.clearImages();
    clearProgress();
    error.value = null;
    success.value = null;
    currentStep.value = "source";
  };

  // Metadata

  type Target = { path: string; groupId: number | null };
  const currentTarget = (): Target | null =>
    selectedAudio.value && { path: selectedAudio.value.path, groupId: editingGroup.value?.id ?? null };

  /** Changes a track, or what the tracks of a release share. */
  const patchMetadata = (target: Target, patch: Partial<UnifiedVideoMetadata>) => {
    const keys = Object.keys(patch) as Array<keyof UnifiedVideoMetadata>;
    if (target.groupId !== null) {
      for (const field of Object.keys(METADATA_FIELDS) as Array<keyof typeof METADATA_FIELDS>) {
        const own = keys.filter((key) => releaseFieldOf(key) === field);
        const group = releases.groups.value.find((g) => g.id === target.groupId);
        if (!group || own.length === 0) continue;
        const values = Object.fromEntries(own.map((key) => [key, patch[key]]));
        releases.setShared(group.id, field, { ...group.shared[field], ...values });
      }
      return;
    }
    const metadata = videoMetadata.value.get(target.path);
    if (!metadata) return;
    for (const key of keys) {
      const field = releaseFieldOf(key);
      if (field && JSON.stringify(metadata[key]) !== JSON.stringify(patch[key])) releases.markChanged(target.path, field);
    }
    videoMetadata.value.set(target.path, { ...metadata, ...patch });
  };

  const updateVideoMetadata = (field: keyof UnifiedVideoMetadata, value: unknown) => {
    const target = currentTarget();
    if (target) patchMetadata(target, { [field]: value });
  };

  /** Links a release to what is selected now, whatever is selected when the release has loaded. */
  const linkReleaseToSelection = () => {
    const target = currentTarget();
    return (release: DiscogsRelease) => {
      if (!target) return;
      const group = releases.groups.value.find((g) => g.id === target.groupId);
      const current = group
        ? { title: group.name, description: group.shared.description.description, tags: group.shared.tags.tags }
        : videoMetadata.value.get(target.path);
      if (current) patchMetadata(target, linkRelease(release, current));
    };
  };

  const useReleaseValue = (field: ReleaseField) => {
    if (selectedAudio.value) releases.useShared(selectedAudio.value.path, field);
  };

  /** The template is applied track by track: without a release it uses each title. */
  const applyDescriptionTemplate = () => {
    const target = currentTarget();
    if (!target) return;
    const group = editingGroup.value;
    if (!group) {
      const metadata = videoMetadata.value.get(target.path);
      const description = metadata && templateDescription(metadata);
      if (!description) return;
      videoMetadata.value.set(target.path, { ...metadata, description });
      const shared = releases.groupOf(target.path)?.shared.description.description;
      if (description !== shared) releases.markChanged(target.path, "description");
      return;
    }
    for (const path of group.trackPaths) {
      const metadata = videoMetadata.value.get(path);
      if (!metadata || releases.isChanged(path, "description")) continue;
      videoMetadata.value.set(path, { ...metadata, description: templateDescription(metadata) ?? metadata.description });
    }
    const description = templateDescription(selectedVideoMetadata.value!);
    if (description) group.shared.description = { description };
  };

  // Discogs, in the image step

  const discogsImages = ref<DiscogsImage[]>([]);
  const isLoadingDiscogsImages = ref(false);
  let discogsSearchTimeout: ReturnType<typeof setTimeout> | undefined;

  const searchDiscogsReleasesForArt = () => discogs.search(discogs.searchQuery.value);

  const setDiscogsSearchQuery = (query: string) => {
    discogs.searchQuery.value = query;
    discogsImages.value = [];
    clearTimeout(discogsSearchTimeout);
    if (query.trim().length < 3) discogs.searchResults.value = [];
    else discogsSearchTimeout = setTimeout(searchDiscogsReleasesForArt, 500);
  };
  watch(selectedAudio, (track) => {
    setDiscogsSearchQuery(
      track && discogs.isAuthenticated.value ? track.name.replace(/\.[^/.]+$/, "").trim() : "",
    );
  });

  const selectDiscogsReleaseForImage = async (result: DiscogsSearchResult) => {
    const track = selectedAudio.value;
    if (!track) return;
    const link = linkReleaseToSelection();
    isLoadingDiscogsImages.value = true;
    try {
      const release = await discogs.selectRelease(result);
      if (!release) return;
      link(release);
      // Another track may be shown by now.
      if (selectedAudio.value !== track) return;
      discogsImages.value = (release.images ?? []).filter((image) => image.uri);
    } finally {
      isLoadingDiscogsImages.value = false;
    }
  };

  // The run

  const isProcessing = ref(false);
  /** True until the request in flight has come back, even after a cancel. */
  const isRunActive = ref(false);
  const cancelRequested = ref(false);
  const bulkResults = ref<BulkVideoResult | null>(null);
  const videoProgresses = ref<Map<number, Progress>>(new Map());
  const isNormalizing = ref(false);
  const normalizationProgress = ref({ total: 0, completed: 0, message: "" });

  /** The tracks of the run, in the order of the request that creates their videos. */
  let run: RunItem[] = [];
  let queue: Upload[] = [];
  let tempFiles: string[] = [];
  let keepsVideos = false;
  let sessionExpired = false;

  const uploads = useYouTubeUploads({
    published: (path, video) => {
      const metadata = videoMetadata.value.get(path);
      if (metadata) videoMetadata.value.set(path, { ...metadata, ...video });
    },
    sessionExpired: () => {
      if (sessionExpired) return;
      sessionExpired = true;
      youtube.isAuthenticated.value = false;
      for (const { index } of queue) {
        uploadProgresses.value.set(index, { progress: 0, message: SESSION_EXPIRED, status: "failed" });
      }
      queue = [];
      // Encoding the rest would be for nothing, unless the files are wanted.
      if (!keepsVideos) invoke("cancel_operation", { operationType: "bulk_video_creation" }).catch(() => {});
    },
  });
  const uploadProgresses = uploads.progress;

  function clearProgress() {
    isNormalizing.value = false;
    normalizationProgress.value = { total: 0, completed: 0, message: "" };
    videoProgresses.value = new Map();
    uploadProgresses.value = new Map();
    bulkResults.value = null;
  }

  let sending: Promise<void> | null = null;
  /** Sends what is ready, one request of up to 3 videos at a time. */
  const sendQueue = () => {
    if (sending || queue.length === 0) return;
    sending = (async () => {
      while (queue.length > 0) {
        await uploads.send(queue.splice(0, 3)).catch((err) => console.error("Upload batch failed:", err));
      }
      sending = null;
    })();
  };

  /** A video is ready. Told by its event, and again by the result of the command. */
  const videoCreated = (item: RunItem, file: string) => {
    if (item.file) return;
    item.file = file;
    if (!keepsVideos) tempFiles.push(file);
    // FFmpeg can finish a video while it is being cancelled.
    if (cancelRequested.value || item.cancelled) return;
    if (sessionExpired) {
      uploadProgresses.value.set(item.index, { progress: 0, message: SESSION_EXPIRED, status: "failed" });
      return;
    }
    uploadProgresses.value.set(item.index, { progress: 0, message: "Queued", status: "pending" });
    queue.push({ index: item.index, source: item.path, videoPath: file, metadata: item.metadata });
    sendQueue();
  };

  const videoFailed = (item: RunItem, reason: string) => {
    const progress = videoProgresses.value.get(item.index);
    if (!progress || progress.status === "failed") return;
    const cancelled = /cancelled/i.test(reason);
    Object.assign(progress, { status: "failed", progress: 0, message: cancelled ? CANCELLED : reason, error: reason });
  };

  useBackendEvents({
    "video-progress-start": ({ index }: { index: number }) => {
      const progress = run[index] && videoProgresses.value.get(run[index].index);
      if (progress) Object.assign(progress, { status: "processing", message: "Starting...", progress: 0 });
    },
    "video-progress-update": (data: { index: number; progress: number; message: string }) => {
      const progress = run[data.index] && videoProgresses.value.get(run[data.index].index);
      if (progress) Object.assign(progress, { progress: Math.round(data.progress), message: data.message });
    },
    "video-progress-complete": (data: { index: number; success: boolean; error?: string; output_file?: string }) => {
      const item = run[data.index];
      if (!item) return;
      if (!data.success || !data.output_file) return videoFailed(item, data.error || "Failed");
      const progress = videoProgresses.value.get(item.index);
      if (progress) Object.assign(progress, { status: "completed", progress: 100, message: "Completed" });
      videoCreated(item, data.output_file);
    },
    "audio-normalization-start": ({ total, message }: { total: number; message: string }) => {
      if (run.length === 0) return;
      isNormalizing.value = true;
      normalizationProgress.value = { total, completed: 0, message };
    },
    "audio-normalization-complete": ({ total, message }: { total: number; message: string }) => {
      if (run.length === 0) return;
      isNormalizing.value = false;
      normalizationProgress.value = { total, completed: total, message };
    },
  });

  const createVideos = async () => {
    const exportsAudio = exportNormalizedAudio.value && normalizeAudio.value;
    const request: BulkVideoRequest = {
      image_inputs: run.map(({ pair, metadata }) => toImageInput(pair, metadata.title)),
      audio_paths: run.map((item) => item.path),
      output_path: keepsVideos ? outputFolder.value! : await invoke<string>("get_temp_dir"),
      config: { width: 1920, height: 1080 },
      normalize_audio: normalizeAudio.value,
      high_pass_filter: normalizeAudio.value ? highPassFilter.value : undefined,
      export_normalized_audio: exportsAudio,
      audio_export_path: (exportsAudio && audioExportFolder.outputFolder.value) || undefined,
    };
    const result = await invoke<BulkVideoResult>("create_bulk_videos", { request });
    if (cancelRequested.value) return;
    bulkResults.value = result;
    for (const [position, file] of result.created ?? []) if (run[position]) videoCreated(run[position], file);
    for (const [path, reason] of result.failed) {
      const item = run.find((i) => i.path === path);
      if (item) videoFailed(item, reason);
    }
  };

  /** Says how the run went, on screen and in the notification. */
  const report = async (failure?: unknown) => {
    const failed = (items: Map<number, Progress>) =>
      [...items.values()].filter((p) => p.status === "failed" && p.message !== CANCELLED).length;
    const uploaded = [...uploadProgresses.value.values()].filter((p) => p.status === "completed");
    const exportFailures = bulkResults.value?.failed_exports ?? [];
    const problems = [
      sessionExpired ? SESSION_EXPIRED : failure ? `Failed: ${failure}` : "",
      failed(uploadProgresses.value) ? `${failed(uploadProgresses.value)} upload(s) failed` : "",
      failed(videoProgresses.value) ? `${failed(videoProgresses.value)} video(s) could not be created` : "",
      exportFailures.length ? `${exportFailures.length} audio export(s) failed (${exportFailures[0][1]})` : "",
      ...uploaded.flatMap((p) => p.warning ?? []),
      uploads.historyError.value ?? "",
    ].filter(Boolean);
    if (problems.length > 0) {
      const nothingDone = uploaded.length === 0 && (failure || sessionExpired);
      error.value = [...(nothingDone ? [] : [`Uploaded ${uploaded.length} video(s)`]), ...problems].join(", ");
    } else if (uploaded.length > 0) {
      success.value = `Successfully uploaded ${uploaded.length} video(s)!`;
    }
    const message = error.value ?? success.value;
    if (message && preferences.value.preferences?.notify_on_upload_complete) {
      await notify(error.value ? "Upload finished with errors" : "Upload complete", message);
    }
  };

  const createAndUpload = async () => {
    if (!canCreateAndUpload.value) return;
    isProcessing.value = true;
    isRunActive.value = true;
    cancelRequested.value = false;
    sessionExpired = false;
    uploads.historyError.value = null;
    error.value = null;
    success.value = null;
    clearProgress();
    queue = [];
    tempFiles = [];
    keepsVideos = saveVideosLocally.value;
    run = audioTracks.value.flatMap(({ path }, index) => {
      const metadata = videoMetadata.value.get(path)!;
      const pair = audioImagePairs.value.get(path)!;
      return metadata.youtubeVideoId ? [] : [{ index, path, pair: { ...pair }, metadata: { ...metadata } }];
    });
    videoProgresses.value = new Map(
      run.map(({ index }) => [index, { progress: 0, message: "Waiting...", status: "pending" }]),
    );
    currentStep.value = "processing";
    // For the thumbnails of the list.
    void images.previewAll();

    let failure: unknown;
    try {
      await createVideos();
    } catch (err) {
      failure = err;
      if (isSessionExpired(err)) sessionExpired = true;
    }
    // The uploads already in flight must reach the history before their files are deleted.
    while (sending) await sending;
    if (tempFiles.length > 0) {
      await invoke("cleanup_temp_videos", { paths: tempFiles }).catch((err) =>
        console.warn("Failed to cleanup temp files:", err),
      );
    }
    run = [];
    // cancelOperation already set the message and the step.
    if (!cancelRequested.value) await report(failure);
    isProcessing.value = false;
    isRunActive.value = false;
  };

  /** Cancel on any phase stops the whole run: encoding, queue and pending uploads. */
  const cancelOperation = async (phaseId: string) => {
    if (!["normalize", "videos", "upload"].includes(phaseId) || !isProcessing.value) return;
    cancelRequested.value = true;
    queue = [];
    const uploadInFlight = !!sending;
    // Normalization runs inside create_bulk_videos, so it shares its token.
    // The backend errors when an operation is not running, which is expected here.
    await Promise.all(
      ["bulk_video_creation", "youtube_upload"].map((operationType) =>
        invoke("cancel_operation", { operationType }).catch(() => {}),
      ),
    );
    clearProgress();
    isProcessing.value = false;
    success.value = null;
    error.value = uploadInFlight
      ? "Cancelled. The upload in progress is stopped. If it was sending its last part, that video may still be published."
      : "Operation cancelled";
    currentStep.value = "options";
  };

  const cancelItem = async (phaseId: string, itemId: string | number) => {
    const index = Number(itemId);
    try {
      if (phaseId === "videos") {
        const position = run.findIndex((item) => item.index === index);
        if (position === -1 || run[position].file) return;
        run[position].cancelled = true;
        videoFailed(run[position], CANCELLED);
        await invoke("cancel_item", { operationType: "bulk_video_creation", itemId: String(position) });
      } else if (phaseId === "upload") {
        queue = queue.filter((upload) => upload.index !== index);
        await uploads.cancel(index);
      }
      // The normalize phase has no per-item progress.
    } catch (err) {
      console.error("Failed to cancel item:", err);
    }
  };

  const unifiedPipeline = computed(() => {
    const phases: PipelinePhase[] = [];
    const itemsByPhase: Record<string, PipelineItem[]> = {};
    const describe = (index: number) => {
      const path = audioTracks.value[index]?.path;
      return {
        name: videoMetadata.value.get(path)?.title || `Video ${index + 1}`,
        thumbnailUrl: images.previewOf(audioImagePairs.value.get(path) ?? null) ?? undefined,
      };
    };
    const counts = (items: Progress[]) => ({
      total: items.length,
      completed: items.filter((p) => p.status === "completed").length,
    });

    const { total, completed, message } = normalizationProgress.value;
    const normalizing = normalizeAudio.value && (isNormalizing.value || completed < total);
    if (normalizeAudio.value) {
      const status: StepStatus = normalizing ? "active" : total > 0 ? "done" : "pending";
      phases.push({ id: "normalize", label: "Normalize audio", description: message || undefined, status, message, total, completed });
    }

    const created = [...videoProgresses.value.values()];
    phases.push({
      id: "videos",
      label: "Create videos",
      description: created.length > 0 ? undefined : "Preparing...",
      status: normalizing ? "pending" : phaseStatus(created),
      ...counts(created),
    });
    itemsByPhase.videos = pipelineItems(
      videoProgresses.value,
      (p) => (p.progress >= 50 ? "Encoding..." : "Processing..."),
      describe,
    );

    const sent = [...uploadProgresses.value.values()];
    // The phase goes on while videos are still being made.
    const moreToCome = sent.length > 0 && phaseStatus(created) === "active";
    const uploadStatus = moreToCome ? "active" : phaseStatus(sent);
    phases.push({
      id: "upload",
      label: "Upload to YouTube",
      description: sent.length === 0 ? "Waiting for first video to complete…" : uploadingLabel(uploadStatus, sent.length),
      status: uploadStatus,
      ...counts(sent),
    });
    itemsByPhase.upload = pipelineItems(uploadProgresses.value, () => "Uploading…", describe);
    return { phases, itemsByPhase };
  });

  // Options

  const setNormalizeAudio = (value: boolean) => {
    normalizeAudio.value = value;
  };
  const setHighPassFilter = (value: boolean) => {
    highPassFilter.value = value;
  };
  const setOutputFolder = (folder: string | null) => {
    outputFolder.value = folder;
  };
  const selectOutputFolder = async () => {
    const path = await open({
      directory: true,
      multiple: false,
      defaultPath: folderFor(FOLDERS.videoOutput, preferences.value.preferences),
    });
    if (!path) return;
    outputFolder.value = path;
    updatePreferences({ last_video_output: path });
  };

  return {
    ...images,
    ready,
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
    audioImagePairs,
    videoMetadata,
    selectedVideoMetadata,
    releases,
    editingGroup,
    groupTracks,
    selectGroup,
    useReleaseValue,
    getPairStatus,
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
    selectFolder,
    selectAudioFiles,
    addAudioFiles,
    selectAudioTrack,
    removeAudioTrack,
    clearSource,
    discogs,
    discogsImages,
    isLoadingDiscogsImages,
    setDiscogsSearchQuery,
    searchDiscogsReleasesForArt,
    selectDiscogsReleaseForImage,
    updateVideoMetadata,
    linkReleaseToSelection,
    applyDescriptionTemplate,
    isProcessing,
    isRunActive,
    videoProgresses,
    uploadProgresses,
    unifiedPipeline,
    createAndUpload,
    cancelOperation,
    cancelItem,
    youtube,
  };
}
