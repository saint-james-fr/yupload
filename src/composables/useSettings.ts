import { computed, reactive, ref, type WritableComputedRef } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";
import { useDescriptionTemplate } from "./useDescriptionTemplate";
import { useDiscogs } from "./useDiscogs";
import { useNotifications } from "./useNotifications";
import { usePredefinedBackgrounds } from "./usePredefinedBackgrounds";
import { getDefaultDescriptionTemplate, usePreferences, type AppPreferences } from "./usePreferences";
import { hasRunningUpload } from "./useUploadJobs";
import { useYouTube } from "./useYouTube";
import { DEFAULT_PRIVACY, IMAGE_EXTENSIONS } from "../lib/constants";
import { FOLDERS, folderFor } from "../lib/folders";
import type { DescriptionTemplate, DiscogsRelease } from "../types";

const EXAMPLE_RELEASE = {
  id: 123456,
  title: "Example Release Title",
  year: 2024,
  artists: [{ name: "Example Artist" }],
  labels: [{ name: "Example Label", catno: "EX-123" }],
  genres: ["Electronic", "Ambient"],
  styles: ["Downtempo", "Experimental"],
  uri: null,
} as Partial<DiscogsRelease> as DiscogsRelease;

export function useSettings() {
  const { preferences, loadPreferences, updatePreferences } = usePreferences();
  const { permissionState, initializePermission, requestPermissionExplicit, notify } = useNotifications();
  const { loadBackgrounds, reloadUserBackgrounds } = usePredefinedBackgrounds();
  const { templateDescription } = useDescriptionTemplate();
  const youtube = useYouTube();
  const discogs = useDiscogs();

  /** A preference as a v-model: shown with its default, saved on change. */
  const preference = <K extends keyof AppPreferences, Default extends AppPreferences[K]>(key: K, fallback: Default) =>
    computed({
      get: () => preferences.value.preferences?.[key] ?? fallback,
      set: (value) => void updatePreferences({ [key]: value }),
    }) as WritableComputedRef<NonNullable<AppPreferences[K]> | Default>;

  const defaults = reactive({
    normalize: preference("default_normalize_for_creation", false),
    highPass: preference("default_high_pass_when_normalizing", false),
    imageStyle: preference("default_image_style", "automatic"),
    fitMode: preference("default_fit_mode", "contain"),
    backgroundId: preference("default_background_predefined_id", null),
    privacy: preference("default_privacy_status", DEFAULT_PRIVACY),
    categoryId: preference("default_category_id", "10"),
    playlistId: preference("default_playlist_id", null),
  });

  // Notifications
  const notifyOnUploadComplete = computed({
    get: () => preferences.value.preferences?.notify_on_upload_complete ?? false,
    set: (enabled) => {
      void updatePreferences({ notify_on_upload_complete: enabled });
      if (enabled) void requestNotificationPermission();
    },
  });
  const isRequestingPermission = ref(false);
  const requestNotificationPermission = async () => {
    isRequestingPermission.value = true;
    await requestPermissionExplicit();
    isRequestingPermission.value = false;
  };

  // Backgrounds
  const isImportingBackground = ref(false);
  const importError = ref<string | null>(null);
  const importBackground = async () => {
    isImportingBackground.value = true;
    importError.value = null;
    try {
      const imagePath = await open({
        multiple: false,
        filters: [{ name: "Images", extensions: IMAGE_EXTENSIONS }],
        defaultPath: folderFor(FOLDERS.imageSource, preferences.value.preferences),
      });
      if (!imagePath) return;
      await invoke("save_predefined_background", { imagePath });
      await reloadUserBackgrounds();
    } catch (err) {
      importError.value = `Could not import the background: ${err}`;
    } finally {
      isImportingBackground.value = false;
    }
  };

  // Description template
  const templateBlocks = computed(() => preferences.value.preferences?.description_template_blocks ?? []);
  const saveTemplate = (blocks: DescriptionTemplate = templateBlocks.value) =>
    updatePreferences({ description_template_blocks: blocks });

  const addTemplateBlock = (type: "tag" | "text") => {
    const id = `${Date.now()}-${Math.random().toString(36).slice(2, 8)}`;
    const content = type === "tag" ? { tagKey: "artist" as const } : { content: "" };
    void saveTemplate([...templateBlocks.value, { id, type, enabled: true, ...content }]);
  };
  const removeTemplateBlock = (index: number) => saveTemplate(templateBlocks.value.filter((_, i) => i !== index));
  const moveTemplateBlock = (from: number, to: number) => {
    const blocks = [...templateBlocks.value];
    blocks.splice(to, 0, ...blocks.splice(from, 1));
    void saveTemplate(blocks);
  };
  const resetTemplateToDefault = () => saveTemplate(getDefaultDescriptionTemplate());

  const descriptionTemplatePreview = computed(() => {
    if (templateBlocks.value.length === 0) return "No blocks yet. Start with a tag or a text block below.";
    if (!templateBlocks.value.some((block) => block.enabled)) {
      return "All blocks are disabled. Enable at least one block to see a preview.";
    }
    return (
      templateDescription({ title: EXAMPLE_RELEASE.title, discogsRelease: EXAMPLE_RELEASE }) ??
      "Template would currently produce an empty description."
    );
  });

  // Logs and data
  const isExportingLogs = ref(false);
  const exportLogs = async () => {
    try {
      isExportingLogs.value = true;
      notify("Logs exported", `Logs saved to: ${await invoke<string>("export_logs")}`);
    } catch (err) {
      if (String(err).includes("cancelled by user")) return;
      console.error("Failed to export logs:", err);
      notify("Export failed", `Failed to export logs: ${err}`);
    } finally {
      isExportingLogs.value = false;
    }
  };

  const clearDataModalOpen = ref(false);
  const isClearingData = ref(false);
  const clearDataError = ref<string | null>(null);

  const openClearDataModal = () => {
    clearDataError.value = null;
    clearDataModalOpen.value = true;
  };

  const runClearAllData = async () => {
    if (hasRunningUpload()) {
      clearDataError.value = "An upload is running. Wait for it to finish, or cancel it, then clear the data.";
      return;
    }
    try {
      isClearingData.value = true;
      clearDataError.value = null;
      await invoke("clear_all_data");
      await youtube.disconnect();
      await discogs.disconnect();
      // Everything the screens still hold was read before: saving any of it would bring it back.
      window.location.reload();
    } catch (err) {
      clearDataError.value = `Failed to clear data: ${err}`;
    } finally {
      isClearingData.value = false;
    }
  };

  const initializeSettings = async () => {
    await loadPreferences();
    await Promise.all([
      initializePermission(),
      loadBackgrounds(),
      discogs.checkAuthStatus(),
      youtube.checkAuthStatus().then(youtube.loadPlaylists),
    ]);
  };

  return {
    youtube,
    discogs,
    defaults,
    notifyOnUploadComplete,
    permissionState,
    isRequestingPermission,
    requestNotificationPermission,
    isImportingBackground,
    importError,
    importBackground,
    templateBlocks,
    saveTemplate,
    addTemplateBlock,
    removeTemplateBlock,
    moveTemplateBlock,
    resetTemplateToDefault,
    descriptionTemplatePreview,
    isExportingLogs,
    exportLogs,
    clearDataModalOpen,
    isClearingData,
    clearDataError,
    openClearDataModal,
    runClearAllData,
    initializeSettings,
  };
}
