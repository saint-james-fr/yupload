import type { AppPreferences } from "../composables/usePreferences";

type FolderKey = Extract<keyof AppPreferences, `preferred_${string}_path` | `last_${string}`>;

/** `preferred` is the folder chosen in Settings, `last` the one used last for this kind of file. */
export type FolderRule = { preferred?: FolderKey; last?: FolderKey };

export const FOLDERS = {
  audioSource: { preferred: "preferred_audio_input_path", last: "last_audio_source" },
  imageSource: { preferred: "preferred_image_input_path", last: "last_image_source" },
  videoSource: { last: "last_upload_source" },
  videoOutput: { preferred: "preferred_video_output_path", last: "last_video_output" },
  exportedAudio: { preferred: "preferred_audio_output_path", last: "last_audio_export_output" },
  normalizedAudio: { preferred: "preferred_audio_output_path", last: "last_normalize_output" },
} satisfies Record<string, FolderRule>;

/** Configured folder, else the last one used for the same kind, else the system default. */
export function folderFor(rule: FolderRule, prefs: AppPreferences | null | undefined): string | undefined {
  return (rule.preferred && prefs?.[rule.preferred]) || (rule.last && prefs?.[rule.last]) || undefined;
}

/** Folder of a file, trailing separator kept so that roots ("/", "C:\") stay valid. */
export function folderOf(filePath: string): string {
  return filePath.slice(0, Math.max(filePath.lastIndexOf("/"), filePath.lastIndexOf("\\")) + 1);
}
