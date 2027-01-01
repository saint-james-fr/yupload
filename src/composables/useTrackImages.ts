/** The image of each track: what the image step shows, changes and previews. */
import { computed, ref, watch, type Ref } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";
import type { AudioImagePair, AudioMetadata } from "../types";
import { DEFAULT_FIT_MODE, DEFAULT_IMAGE_STYLE } from "../types";
import { IMAGE_EXTENSIONS } from "../lib/constants";
import { hasBackground } from "../lib/creation-helpers";
import { FOLDERS, folderFor, folderOf } from "../lib/folders";
import { usePredefinedBackgrounds } from "./usePredefinedBackgrounds";
import { usePreferences } from "./usePreferences";
import type { ReleaseGroup, useReleaseGroups } from "./useReleaseGroups";

export type AudioTrack = { path: string; name: string; metadata: AudioMetadata | null };

export function useTrackImages(batch: {
  tracks: Ref<AudioTrack[]>;
  pairs: Ref<Map<string, AudioImagePair>>;
  releases: ReturnType<typeof useReleaseGroups<any>>;
  selected: Ref<AudioTrack | null>;
  /** Set while a release is edited instead of one track. */
  editingGroup: Ref<ReleaseGroup | null>;
  error: Ref<string | null>;
}) {
  const { tracks, pairs, releases, selected, editingGroup, error } = batch;
  const { preferences, updatePreferences } = usePreferences();
  const backgrounds = usePredefinedBackgrounds();

  const currentPair = computed<AudioImagePair | null>(() => {
    if (!selected.value) return null;
    const shared = editingGroup.value?.shared.image;
    return shared
      ? { ...(shared as AudioImagePair), audioPath: selected.value.path }
      : (pairs.value.get(selected.value.path) ?? null);
  });

  /** Changes the image shown: of the release, or of the track, which then counts as changed by hand. */
  const patchPair = (patch: Partial<AudioImagePair>) => {
    const before = currentPair.value;
    if (!before) return;
    const changed = (Object.keys(patch) as Array<keyof AudioImagePair>).some(
      (key) => (before[key] ?? null) !== (patch[key] ?? null),
    );
    if (!changed) return;
    const { audioPath, ...image } = { ...before, ...patch };
    if (editingGroup.value) {
      releases.setShared(editingGroup.value.id, "image", image);
      return;
    }
    releases.markChanged(audioPath, "image");
    pairs.value.set(audioPath, { ...image, audioPath });
  };

  const currentImagePath = computed(() => currentPair.value?.imagePath ?? null);
  const currentImageStyle = computed({
    get: () => currentPair.value?.imageStyle ?? DEFAULT_IMAGE_STYLE,
    set: (imageStyle) => patchPair({ imageStyle }),
  });
  const currentFitMode = computed({
    get: () => currentPair.value?.fitMode ?? DEFAULT_FIT_MODE,
    set: (fitMode) => patchPair({ fitMode }),
  });
  const currentBackgroundPath = computed(() => currentPair.value?.backgroundPath ?? null);
  const currentBackgroundPredefinedId = computed(() => currentPair.value?.backgroundPredefinedId ?? null);
  /** What is typed in the two URL fields, taken when the field is left. */
  const currentImageUrl = ref("");
  const currentBackgroundUrl = ref("");
  watch(
    currentPair,
    (pair) => {
      currentImageUrl.value = pair?.imageUrl ?? "";
      currentBackgroundUrl.value = pair?.backgroundUrl ?? "";
    },
    { flush: "sync" },
  );

  // Previews

  /** The command that draws a pair, and its key. Null when there is nothing to draw. */
  const previewRequest = (pair: AudioImagePair | null) => {
    if (!pair) return null;
    const style = pair.imageStyle ?? DEFAULT_IMAGE_STYLE;
    const withBackground = hasBackground(pair);
    let main = pair.imagePath || pair.imageUrl;
    if (style === "background-only") {
      if (!withBackground) return null;
      const library = [...backgrounds.predefinedBackgrounds.value, ...backgrounds.userBackgrounds.value];
      main ||=
        pair.backgroundPath ||
        pair.backgroundUrl ||
        library.find((bg) => bg.id === pair.backgroundPredefinedId)?.imagePath ||
        null;
    }
    if (!main) return null;
    const args = {
      imagePath: main,
      width: 1920,
      height: 1080,
      imageStyle: style === "custom-background" && !withBackground ? DEFAULT_IMAGE_STYLE : style,
      fitMode: pair.fitMode ?? DEFAULT_FIT_MODE,
      backgroundPath: pair.backgroundPath ?? undefined,
      backgroundUrl: pair.backgroundUrl ?? undefined,
      backgroundPredefinedId: pair.backgroundPredefinedId ?? undefined,
    };
    return { key: JSON.stringify(args), args };
  };

  const previews = ref<Map<string, string>>(new Map());
  const loading = ref<Set<string>>(new Set());
  const previewErrors = ref<Map<string, string>>(new Map());

  const ensurePreview = async (pair: AudioImagePair | null) => {
    const request = previewRequest(pair);
    if (!request || previews.value.has(request.key) || loading.value.has(request.key)) return;
    loading.value.add(request.key);
    previewErrors.value.delete(request.key);
    try {
      previews.value.set(request.key, await invoke<string>("generate_image_preview", { args: request.args }));
    } catch (err) {
      console.error("Failed to generate preview:", err);
      previewErrors.value.set(request.key, String(err));
    } finally {
      loading.value.delete(request.key);
    }
  };

  const previewOf = (pair: AudioImagePair | null) => previews.value.get(previewRequest(pair)?.key ?? "") ?? null;
  const currentKey = computed(() => previewRequest(currentPair.value)?.key ?? "");
  const previewImage = computed(() => previews.value.get(currentKey.value) ?? null);
  const previewError = computed(() => previewErrors.value.get(currentKey.value) ?? null);
  const isGeneratingPreview = computed(() => loading.value.has(currentKey.value));
  watch(currentKey, () => ensurePreview(currentPair.value));

  watch(currentImageStyle, (style) => {
    if (style === "custom-background" || style === "background-only") void backgrounds.loadBackgrounds();
  });

  /** One at a time: a batch has up to 100 tracks. */
  const previewAll = async () => {
    for (const { path } of tracks.value) await ensurePreview(pairs.value.get(path) ?? null);
  };

  // Choosing an image

  const pickImage = async () => {
    const path = await open({
      multiple: false,
      filters: [{ name: "Images", extensions: IMAGE_EXTENSIONS }],
      defaultPath: folderFor(FOLDERS.imageSource, preferences.value.preferences),
    });
    if (path) updatePreferences({ last_image_source: folderOf(path) });
    return path;
  };

  const selectImageFile = async () => {
    error.value = null;
    try {
      const imagePath = await pickImage();
      if (imagePath) patchPair({ imagePath, imageUrl: null });
    } catch (err) {
      error.value = `Failed to select image: ${err}`;
    }
  };
  const selectImageFromFolder = (imagePath: string) => patchPair({ imagePath, imageUrl: null });
  const setImageUrl = (imageUrl: string) => patchPair({ imagePath: null, imageUrl });

  /** Leaving the field empty only clears an image that came from a URL. */
  const applyImageFromUrl = () => {
    const imageUrl = currentImageUrl.value.trim();
    if (imageUrl) setImageUrl(imageUrl);
    else patchPair({ imageUrl: null });
  };

  const currentSource = computed(() => currentPair.value?.imageUrl || currentPair.value?.imagePath || "");
  const hasSelectedImage = computed(() => !!currentSource.value);
  const editingImageSrc = ref("");
  const isImageEditorOpen = computed(() => !!editingImageSrc.value);
  const openImageEditor = () => (editingImageSrc.value = currentSource.value);
  const closeImageEditor = () => (editingImageSrc.value = "");
  const handleEditedImage = (dataUrl: string) => {
    setImageUrl(dataUrl);
    closeImageEditor();
  };

  /** The images of the other tracks, each one once. */
  const previousGeneratedImages = computed(() => {
    const source = (pair: AudioImagePair) => pair.imagePath || pair.imageUrl || "";
    const seen = new Set([source(currentPair.value ?? ({} as AudioImagePair))]);
    return tracks.value.flatMap((track) => {
      const pair = pairs.value.get(track.path);
      if (!pair || track.path === selected.value?.path || !source(pair) || seen.has(source(pair))) return [];
      seen.add(source(pair));
      return [{ trackName: track.name, pair, previewDataUrl: previewOf(pair) }];
    });
  });
  const selectPreviousGeneratedImage = ({ audioPath: _, ...image }: AudioImagePair) => patchPair(image);

  // Choosing a background

  const selectBackgroundFile = async () => {
    try {
      const backgroundPath = await pickImage();
      if (backgroundPath) patchPair({ backgroundPath, backgroundUrl: null, backgroundPredefinedId: null });
    } catch (err) {
      error.value = `Failed to select background: ${err}`;
    }
  };
  const setBackgroundFromUrl = () => {
    const backgroundUrl = currentBackgroundUrl.value.trim();
    if (backgroundUrl) patchPair({ backgroundUrl, backgroundPath: null, backgroundPredefinedId: null });
    else patchPair({ backgroundUrl: null });
  };
  const setBackgroundPredefined = (backgroundPredefinedId: string) =>
    patchPair({ backgroundPredefinedId, backgroundPath: null, backgroundUrl: null });

  const importBackground = async () => {
    try {
      const imagePath = await pickImage();
      if (!imagePath) return;
      await invoke("save_predefined_background", { imagePath });
      await backgrounds.reloadUserBackgrounds();
    } catch (err) {
      console.error("Failed to import background:", err);
      backgrounds.userBackgroundsLoadError.value = `Could not import background: ${err}`;
    }
  };

  const favoriteBackgroundId = computed(
    () => preferences.value.preferences?.default_background_predefined_id ?? null,
  );
  const setFavoriteBackground = (id: string | null) => updatePreferences({ default_background_predefined_id: id });

  const clearImages = () => {
    previews.value.clear();
    closeImageEditor();
  };

  return {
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
    previewOf,
    previewAll,
    predefinedBackgrounds: backgrounds.predefinedBackgrounds,
    isLoadingPredefinedBackgrounds: backgrounds.isLoadingPredefinedBackgrounds,
    predefinedBackgroundsLoadError: backgrounds.predefinedBackgroundsLoadError,
    userBackgrounds: backgrounds.userBackgrounds,
    isLoadingUserBackgrounds: backgrounds.isLoadingUserBackgrounds,
    userBackgroundsLoadError: backgrounds.userBackgroundsLoadError,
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
    clearImages,
  };
}
