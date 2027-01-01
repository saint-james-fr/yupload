import { ref } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { usePreferences } from "./usePreferences";

export type Background = { id: string; label: string; imagePath: string };

const predefinedBackgrounds = ref<Background[]>([]);
const isLoadingPredefinedBackgrounds = ref(false);
const predefinedBackgroundsLoadError = ref<string | null>(null);

const userBackgrounds = ref<Background[]>([]);
const isLoadingUserBackgrounds = ref(false);
const userBackgroundsLoadError = ref<string | null>(null);

/** One load for the whole app, tried again after a failure. */
let loaded: Promise<void> | null = null;

export const usePredefinedBackgrounds = () => {
  const { preferences, loadPreferences, updatePreferences } = usePreferences();
  const favourite = () => preferences.value.preferences?.default_background_predefined_id;

  const list = async (command: string): Promise<Background[]> =>
    (await invoke<Array<[string, string, string]>>(command)).map(([id, label, imagePath]) => ({ id, label, imagePath }));

  const loadPredefined = async () => {
    isLoadingPredefinedBackgrounds.value = true;
    predefinedBackgroundsLoadError.value = null;
    try {
      const backgrounds = await list("list_predefined_backgrounds");
      // The favourite comes first.
      predefinedBackgrounds.value = backgrounds.sort(
        (a, b) => Number(b.id === favourite()) - Number(a.id === favourite()),
      );
    } catch (err) {
      console.error("Failed to load backgrounds:", err);
      predefinedBackgroundsLoadError.value = "Could not load templates.";
    } finally {
      isLoadingPredefinedBackgrounds.value = false;
    }
  };

  const reloadUserBackgrounds = async () => {
    isLoadingUserBackgrounds.value = true;
    userBackgroundsLoadError.value = null;
    try {
      userBackgrounds.value = await list("list_user_backgrounds");
    } catch (err) {
      console.error("Failed to load user backgrounds:", err);
      userBackgroundsLoadError.value = "Could not load user backgrounds.";
    } finally {
      isLoadingUserBackgrounds.value = false;
    }
  };

  const load = async () => {
    await loadPreferences();
    await Promise.all([loadPredefined(), reloadUserBackgrounds()]);
    if (predefinedBackgroundsLoadError.value || userBackgroundsLoadError.value) {
      loaded = null;
      return;
    }
    // A favourite that is in neither list is gone: new tracks would have no background.
    const id = favourite();
    if (id && ![...predefinedBackgrounds.value, ...userBackgrounds.value].some((bg) => bg.id === id)) {
      await updatePreferences({ default_background_predefined_id: null });
    }
  };
  const loadBackgrounds = () => (loaded ??= load());

  return {
    predefinedBackgrounds,
    isLoadingPredefinedBackgrounds,
    predefinedBackgroundsLoadError,
    userBackgrounds,
    isLoadingUserBackgrounds,
    userBackgroundsLoadError,
    loadBackgrounds,
    reloadUserBackgrounds,
  };
};
