import { ref } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { DEFAULT_PRIVACY, YOUTUBE_PRIVACY_OPTIONS } from "../lib/constants";
import type { ImageStyle, FitMode, DescriptionTagKey, DescriptionTemplate } from "../types";

export type AppPreferences = {
  // Output paths - separate for audio and video
  preferred_audio_output_path?: string | null;
  preferred_video_output_path?: string | null;

  // Predefined input paths for file selection
  preferred_audio_input_path?: string | null;
  preferred_image_input_path?: string | null;

  // Creation defaults
  default_normalize_for_creation?: boolean | null;
  default_high_pass_when_normalizing?: boolean | null;
  default_image_style?: ImageStyle | null;
  default_fit_mode?: FitMode | null;
  default_background_predefined_id?: string | null;

  // Upload defaults
  default_privacy_status?: "public" | "private" | "unlisted" | "draft" | null;
  default_category_id?: string | null;
  default_playlist_id?: string | null;

  // Notifications
  notify_on_upload_complete?: boolean | null;

  // Audio normalization output behaviour
  // When true or null: add "-normalized" to the name. When false: keep the original name.
  // Either way the source is never overwritten.
  normalize_audio_add_suffix?: boolean | null;

  // Last-used paths per flow
  last_audio_source?: string | null;
  last_image_source?: string | null;
  last_video_output?: string | null;
  last_normalize_output?: string | null;
  last_audio_export_output?: string | null;
  last_upload_source?: string | null;

  // Description template (blocks of tags + free text)
  description_template_blocks?: DescriptionTemplate | null;

  // Free text read by an agent connected through MCP
  agent_instructions?: string | null;

  // Unified upload defaults
  default_save_videos_locally?: boolean | null;
};

type PreferencesState = {
  preferences: AppPreferences | null;
  isLoading: boolean;
  isSaving: boolean;
  error: string | null;
};

const state = ref<PreferencesState>({
  preferences: null,
  isLoading: false,
  isSaving: false,
  error: null
});

let loading: Promise<void> | null = null;
let saves: Promise<unknown> = Promise.resolve();

const DEFAULT_TEMPLATE_TAGS: DescriptionTagKey[] = [
  "artist", "release", "label", "catalogNumber", "genres", "styles", "year",
];

export const getDefaultDescriptionTemplate = (): DescriptionTemplate => {
  const now = Date.now();
  const tag = (tagKey: DescriptionTagKey) =>
    ({ id: `${tagKey}-${now}`, type: "tag", enabled: true, tagKey }) as const;
  return [
    ...DEFAULT_TEMPLATE_TAGS.map(tag),
    { id: `divider-${now}`, type: "text", enabled: true, content: "" },
    tag("discogsUrl"),
  ];
};

const IMAGE_STYLES: ImageStyle[] = ["automatic", "fit16x9", "custom-background", "background-only"];
const FIT_MODES: FitMode[] = ["contain", "cover"];
const PRIVACY_STATUSES: string[] = YOUTUBE_PRIVACY_OPTIONS.map((option) => option.value);

/** One save at a time, each with everything known when it starts: none can undo another. */
const save = () => {
  const run = saves.then(() => invoke("set_app_preferences", { prefs: state.value.preferences }));
  saves = run.catch(() => {});
  return run;
};

const load = async () => {
  try {
    state.value.isLoading = true;
    state.value.error = null;
    const prefs: AppPreferences = { ...(await invoke<AppPreferences>("get_app_preferences")) };

    if (prefs.default_image_style && !IMAGE_STYLES.includes(prefs.default_image_style)) {
      prefs.default_image_style = "automatic";
    }
    if (prefs.default_fit_mode && !FIT_MODES.includes(prefs.default_fit_mode)) {
      prefs.default_fit_mode = "contain";
    }
    if (prefs.default_privacy_status && !PRIVACY_STATUSES.includes(prefs.default_privacy_status)) {
      prefs.default_privacy_status = DEFAULT_PRIVACY;
    }

    // An empty template is a choice; only a missing one gets the default.
    const firstRun = !prefs.description_template_blocks;
    if (firstRun) prefs.description_template_blocks = getDefaultDescriptionTemplate();
    state.value.preferences = prefs;
    if (firstRun) await save();
  } catch (err) {
    console.error("Failed to load preferences:", err);
    state.value.error = String(err);
  } finally {
    state.value.isLoading = false;
  }
};

export const usePreferences = () => {
  const loadPreferences = async () => {
    if (state.value.preferences) return;
    loading ??= load().finally(() => (loading = null));
    await loading;
  };

  const updatePreferences = async (patch: Partial<AppPreferences>) => {
    // Saving a patch on top of nothing would erase what is stored.
    await loadPreferences();
    const before = state.value.preferences;
    if (!before) return;
    state.value.preferences = { ...before, ...patch };
    state.value.error = null;
    state.value.isSaving = true;
    try {
      await save();
    } catch (err) {
      console.error("Failed to save preferences:", err);
      const restored = Object.fromEntries(
        Object.keys(patch).map((key) => [key, before[key as keyof AppPreferences]]),
      );
      state.value.preferences = { ...state.value.preferences, ...restored };
      state.value.error = String(err);
    } finally {
      state.value.isSaving = false;
    }
  };

  return {
    preferences: state,
    loadPreferences,
    updatePreferences
  };
};
