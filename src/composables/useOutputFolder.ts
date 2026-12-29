import { ref } from "vue";
import { open } from "@tauri-apps/plugin-dialog";
import { folderFor, type FolderRule } from "../lib/folders";
import { usePreferences } from "./usePreferences";

/** A folder field backed by preferences. A picked folder is saved as `last`, or as `preferred` on the Settings screen. */
export function useOutputFolder(rule: FolderRule) {
  const { preferences, updatePreferences } = usePreferences();
  const outputFolder = ref<string | null>(null);
  const isLoading = ref(false);
  const error = ref<string | null>(null);

  const loadFromPreferences = async () => {
    const folder = folderFor(rule, preferences.value.preferences);
    if (folder) outputFolder.value = folder;
  };

  const selectFolder = async () => {
    try {
      isLoading.value = true;
      error.value = null;
      const path = await open({
        directory: true,
        multiple: false,
        defaultPath: folderFor(rule, preferences.value.preferences)
      });
      if (path && typeof path === "string") {
        outputFolder.value = path;
        const key = rule.last ?? rule.preferred;
        if (key) await updatePreferences({ [key]: path });
      }
    } catch (err) {
      error.value = `Failed to select folder: ${err}`;
    } finally {
      isLoading.value = false;
    }
  };

  const clear = () => {
    outputFolder.value = null;
    error.value = null;
  };

  return {
    outputFolder,
    isLoading,
    error,
    loadFromPreferences,
    selectFolder,
    clear
  };
}
