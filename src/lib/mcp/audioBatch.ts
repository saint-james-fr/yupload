import type { useUnifiedUploadFlow } from "../../composables/useUnifiedUploadFlow";
import { useDescriptionTemplate } from "../../composables/useDescriptionTemplate";
import { releaseFieldOf } from "../../composables/useReleaseGroups";
import type { VideoMetadataItem } from "../../types";
import { imagePatch, metadataPatches, releasePatch, targets, trackState, type BatchController } from "./batch";

/** The "create videos and upload" screen, as an agent sees it. */
export function audioBatch(flow: ReturnType<typeof useUnifiedUploadFlow>): BatchController {
  const { audioTracks, videoMetadata, audioImagePairs, releases } = flow;
  const paths = () => audioTracks.value.map((t) => t.path);
  const metadataOf = (path: string) => videoMetadata.value.get(path)!;

  const assign = (chosen: string[], patch: Partial<VideoMetadataItem>) => {
    const field = releaseFieldOf(Object.keys(patch)[0]);
    if (field) releases.assign(chosen, field, patch);
    else chosen.forEach((path) => videoMetadata.value.set(path, { ...metadataOf(path), ...patch }));
  };

  return {
    add: async (files) => {
      await flow.addAudioFiles(files);
      if (flow.error.value) throw new Error(flow.error.value);
    },

    read: () => ({
      kind: "audio",
      error: flow.error.value,
      success: flow.success.value,
      options: {
        normalize_audio: flow.normalizeAudio.value,
        high_pass_filter: flow.highPassFilter.value,
        save_videos_to: flow.saveVideosLocally.value ? flow.outputFolder.value : null,
      },
      tracks: audioTracks.value.map(({ path }, index) => {
        const pair = audioImagePairs.value.get(path);
        const progress = flow.uploadProgresses.value.get(index) ?? flow.videoProgresses.value.get(index);
        return {
          ...trackState(path, metadataOf(path)),
          image: {
            // Cover art is a data URL: too long to be of use.
            source: pair?.imagePath ?? (pair?.imageUrl?.startsWith("data:") ? "cover art of the file" : (pair?.imageUrl ?? null)),
            style: pair?.imageStyle,
            fit_mode: pair?.fitMode,
          },
          errors: flow.getPairStatus(path) === "unassigned" ? ["No image"] : [],
          status: progress?.status,
          message: progress?.message,
          url: metadataOf(path).youtubeUrl,
        };
      }),
    }),

    cancel: async (track) => {
      if (!track) return flow.cancelOperation("upload");
      const [index] = targets({ tracks: [track] }, paths()).map((path) => paths().indexOf(path));
      await flow.cancelItem("videos", index);
      await flow.cancelItem("upload", index);
    },

    update: async (update, mustBeOpen) => {
      // The saved options must not arrive after the agent's.
      await flow.ready;
      const chosen = targets(update, paths());
      // Everything that can be refused is checked before anything changes.
      const patches = metadataPatches(update);
      const image = update.image ? imagePatch(update.image) : null;

      if (update.discogs_release_id) {
        const { description, tags, ...link } = await releasePatch(update.discogs_release_id, metadataOf(chosen[0]));
        mustBeOpen();
        assign(chosen, link);
        assign(chosen, { description });
        if (tags) assign(chosen, { tags });
      }
      if (update.apply_template) {
        const { templateDescription } = useDescriptionTemplate();
        // Without a release the template uses each track's title.
        const described = new Map<string, string[]>();
        for (const path of chosen) {
          const description = templateDescription(metadataOf(path)) ?? metadataOf(path).description;
          described.set(description, [...(described.get(description) ?? []), path]);
        }
        described.forEach((tracks, description) => assign(tracks, { description }));
      }
      patches.forEach((patch) => assign(chosen, patch));
      if (image && Object.keys(image).length) releases.assign(chosen, "image", image);

      if (typeof update.normalize_audio === "boolean") flow.setNormalizeAudio(update.normalize_audio);
      if (typeof update.high_pass_filter === "boolean") flow.setHighPassFilter(update.high_pass_filter);
      if (typeof update.save_videos_to === "string") {
        flow.saveVideosLocally.value = !!update.save_videos_to;
        flow.setOutputFolder(update.save_videos_to || null);
      }
    },
  };
}
