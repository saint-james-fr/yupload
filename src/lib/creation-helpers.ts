import type { AudioImagePair, AudioMetadata, DiscogsRelease, FitMode, ImageInput, ImageStyle } from "../types";
import { DEFAULT_IMAGE_STYLE, DEFAULT_FIT_MODE } from "../types";

/** What a new track takes from the saved settings. */
type CreationDefaults = {
  default_image_style?: ImageStyle | null;
  default_fit_mode?: FitMode | null;
  default_background_predefined_id?: string | null;
} | null | undefined;

/** The cover of a file, unless the file says nothing else about itself: that picture can be anything. */
export const albumArt = (metadata: AudioMetadata | null | undefined): string | null =>
  ((metadata?.artist || metadata?.title) && metadata.image_data_url) || null;

/** The image of a track that was just added: its cover, in the user's usual frame. */
export const newPair = (
  track: { path: string; metadata?: AudioMetadata | null },
  prefs?: CreationDefaults,
): AudioImagePair => ({
  audioPath: track.path,
  imagePath: null,
  imageUrl: albumArt(track.metadata),
  imageStyle: prefs?.default_image_style ?? DEFAULT_IMAGE_STYLE,
  fitMode: prefs?.default_fit_mode ?? DEFAULT_FIT_MODE,
  backgroundPath: null,
  backgroundUrl: null,
  backgroundPredefinedId: prefs?.default_background_predefined_id ?? null,
});

export const hasBackground = (pair: AudioImagePair) =>
  !!(pair.backgroundPath || pair.backgroundUrl || pair.backgroundPredefinedId);

/** Whether a video can be made from this image. */
export const hasImage = (pair: AudioImagePair) =>
  pair.imageStyle === "background-only" ? hasBackground(pair) : !!(pair.imagePath || pair.imageUrl);

/** The image as the back end takes it. */
export function toImageInput(pair: AudioImagePair, title: string): ImageInput {
  if (!hasImage(pair)) throw new Error(`“${title}” has no image`);
  const style = pair.imageStyle ?? DEFAULT_IMAGE_STYLE;
  const background = {
    background_path: pair.backgroundPath ?? undefined,
    background_url: pair.backgroundUrl ?? undefined,
    background_predefined_id: pair.backgroundPredefinedId ?? undefined,
  };
  if (style === "background-only") return { image_style: style, ...background };
  return {
    image_path: pair.imagePath ?? undefined,
    image_url: pair.imageUrl ?? undefined,
    image_style: style === "custom-background" && !hasBackground(pair) ? DEFAULT_IMAGE_STYLE : style,
    fit_mode: pair.fitMode ?? DEFAULT_FIT_MODE,
    ...background,
  };
}

type Described = {
  description: string;
  discogsRelease: DiscogsRelease | null;
  discogsReleaseId: number | null;
};

/**
 * Copies a description to another video. The release it was written from goes along,
 * since the upload history reads it, unless the target is already linked to one.
 */
export function withDescriptionOf<T extends Described>(source: Described, target: T): T {
  const release = target.discogsRelease ?? source.discogsRelease;
  return {
    ...target,
    description: source.description,
    discogsRelease: release,
    discogsReleaseId: release?.id ?? target.discogsReleaseId
  };
}
