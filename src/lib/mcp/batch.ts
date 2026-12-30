/**
 * What an agent asks of a batch, turned into the values the screens hold.
 * Both upload screens implement `BatchController`, so an agent and the user drive the same code.
 */
import { invoke } from "@tauri-apps/api/core";
import { useDescriptionTemplate, type VideoUploadMetadata } from "../../composables/useDescriptionTemplate";
import { YOUTUBE_CATEGORIES, YOUTUBE_PRIVACY_OPTIONS } from "../constants";
import type { DiscogsRelease, FitMode, ImageStyle } from "../../types";

export type BatchUpdate = {
  tracks?: string[] | null;
  title?: string | null;
  description?: string | null;
  tags?: string[] | null;
  category_id?: string | null;
  privacy?: string | null;
  publish_at?: string | null;
  playlist_id?: string | null;
  made_for_kids?: boolean | null;
  discogs_release_id?: number | null;
  apply_template?: boolean | null;
  image?: {
    image_path?: string | null;
    image_url?: string | null;
    style?: string | null;
    fit_mode?: string | null;
    background_path?: string | null;
  } | null;
  normalize_audio?: boolean | null;
  high_pass_filter?: boolean | null;
  save_videos_to?: string | null;
};

export type BatchController = {
  add: (files: string[]) => Promise<void>;
  read: () => Record<string, unknown> & { tracks: Array<Record<string, unknown>> };
  update: (update: BatchUpdate) => Promise<void>;
  /** The whole run, or the one track. */
  cancel: (track?: string | null) => Promise<void>;
};

const present = <T>(value: T | null | undefined): value is T => value !== null && value !== undefined;

/** The files an update is about: all of them unless some are named. */
export function targets(update: BatchUpdate, paths: string[]): string[] {
  const chosen = update.tracks?.length ? update.tracks : paths;
  const unknown = chosen.filter((path) => !paths.includes(path));
  if (unknown.length) throw new Error(`Not in this batch: ${unknown.join(", ")}`);
  if (present(update.title) && chosen.length !== 1) throw new Error("A title needs exactly one track");
  return chosen;
}

/** The value of a `datetime-local` field, which the editor and the upload read. */
const localMinutes = (date: Date) =>
  new Date(date.getTime() - date.getTimezoneOffset() * 60_000).toISOString().slice(0, 16);

/** The fields given as they are, checked, under the names the screens use. */
export function metadataPatches(update: BatchUpdate): Array<Partial<VideoUploadMetadata>> {
  const patches: Array<Partial<VideoUploadMetadata>> = [];
  if (present(update.title)) patches.push({ title: update.title });
  if (present(update.description)) patches.push({ description: update.description });
  if (present(update.tags)) patches.push({ tags: update.tags });
  if (present(update.category_id)) {
    if (!YOUTUBE_CATEGORIES.some((c) => c.value === update.category_id)) {
      throw new Error(`Unknown category. Use one of: ${YOUTUBE_CATEGORIES.map((c) => `${c.value} ${c.label}`).join(", ")}`);
    }
    patches.push({ categoryId: update.category_id });
  }
  if (present(update.playlist_id)) patches.push({ playlistId: update.playlist_id || null });
  if (present(update.made_for_kids)) patches.push({ selfDeclaredMadeForKids: update.made_for_kids });

  const privacy = update.privacy as VideoUploadMetadata["privacyStatus"] | null | undefined;
  if (present(privacy) && !YOUTUBE_PRIVACY_OPTIONS.some((o) => o.value === privacy)) {
    throw new Error("Privacy is public, unlisted, private or draft");
  }
  if (update.publish_at) {
    const date = new Date(update.publish_at);
    if (Number.isNaN(date.getTime()) || date.getTime() <= Date.now()) {
      throw new Error("publish_at must be a date in the future, in ISO 8601");
    }
    if (present(privacy) && privacy !== "private") throw new Error("Only a private video can be scheduled");
    patches.push({ privacyStatus: "private", publishAt: localMinutes(date) });
  } else if (present(privacy)) {
    patches.push(privacy === "private" && update.publish_at !== "" ? { privacyStatus: privacy } : { privacyStatus: privacy, publishAt: null });
  } else if (update.publish_at === "") {
    patches.push({ publishAt: null });
  }
  return patches;
}

/** The release and what the app fills from it, the same for every track it is linked to. */
export async function releasePatch(releaseId: number, current: VideoUploadMetadata): Promise<Partial<VideoUploadMetadata>> {
  const release = await invoke<DiscogsRelease>("get_discogs_release", { releaseId });
  const filled = { ...current, discogsRelease: release, discogsReleaseId: release.id, tags: [] as string[] };
  useDescriptionTemplate().autofillMetadataFromRelease(release, filled);
  const { discogsRelease, discogsReleaseId, description, tags } = filled;
  return { discogsRelease, discogsReleaseId, description, tags };
}

export function imagePatch(image: NonNullable<BatchUpdate["image"]>) {
  const styles: ImageStyle[] = ["automatic", "fit16x9", "custom-background", "background-only"];
  const fits: FitMode[] = ["contain", "cover"];
  if (image.style && !styles.includes(image.style as ImageStyle)) throw new Error(`Style is one of ${styles.join(", ")}`);
  if (image.fit_mode && !fits.includes(image.fit_mode as FitMode)) throw new Error("Fit mode is contain or cover");
  if (image.image_path && image.image_url) throw new Error("Give image_path or image_url, not both");
  return {
    ...(image.image_path ? { imagePath: image.image_path, imageUrl: null, usePrevious: false } : {}),
    ...(image.image_url ? { imageUrl: image.image_url, imagePath: null, usePrevious: false } : {}),
    ...(image.style ? { imageStyle: image.style as ImageStyle } : {}),
    ...(image.fit_mode ? { fitMode: image.fit_mode as FitMode } : {}),
    ...(image.background_path
      ? { backgroundPath: image.background_path, backgroundUrl: null, backgroundPredefinedId: null }
      : {}),
  };
}

/** A track as the agent reads it. The release is reduced to its number. */
export const trackState = (path: string, m: VideoUploadMetadata) => ({
  path,
  title: m.title,
  description: m.description,
  tags: m.tags,
  category_id: m.categoryId,
  privacy: m.privacyStatus,
  publish_at: m.publishAt,
  playlist_id: m.playlistId,
  made_for_kids: m.selfDeclaredMadeForKids,
  discogs_release_id: m.discogsReleaseId,
});
