import type { useVideoUploadFlow } from "../../composables/useVideoUploadFlow";
import { useDescriptionTemplate } from "../../composables/useDescriptionTemplate";
import type { VideoMetadataItem } from "../../types";
import { metadataPatches, releasePatch, targets, trackState, type BatchController } from "./batch";

/** The "upload existing videos" screen, as an agent sees it. */
export function videoBatch(flow: ReturnType<typeof useVideoUploadFlow>): BatchController {
  const { videos } = flow;

  return {
    add: async (files) => {
      await flow.addVideos(files);
      if (flow.error.value) throw new Error(flow.error.value);
    },

    read: () => ({
      kind: "video",
      error: flow.error.value,
      success: flow.success.value,
      tracks: videos.value.map((video, index) => {
        const progress = flow.uploadProgress.value.get(index);
        return {
          ...trackState(video.videoPath, video),
          errors: [] as string[],
          status: progress?.status,
          message: progress?.message,
          url: video.youtubeUrl,
        };
      }),
    }),

    cancel: async (track) => {
      if (!track) return flow.cancelOperation("upload");
      const paths = videos.value.map((v) => v.videoPath);
      await flow.cancelItem("upload", paths.indexOf(targets({ tracks: [track] }, paths)[0]));
    },

    update: async (update, mustBeOpen) => {
      if (
        update.image ||
        typeof update.normalize_audio === "boolean" ||
        typeof update.high_pass_filter === "boolean" ||
        typeof update.save_videos_to === "string"
      ) {
        throw new Error("Images and audio options are for audio files: these videos are uploaded as they are");
      }
      const chosen = targets(update, videos.value.map((v) => v.videoPath));
      const patches = metadataPatches(update);
      const apply = (change: (video: VideoMetadataItem) => Partial<VideoMetadataItem>) => {
        videos.value = videos.value.map((v) => (chosen.includes(v.videoPath) ? { ...v, ...change(v) } : v));
      };

      if (update.discogs_release_id) {
        const first = videos.value.find((v) => v.videoPath === chosen[0])!;
        const filled = await releasePatch(update.discogs_release_id, first);
        mustBeOpen();
        apply(() => filled);
      }
      if (update.apply_template) {
        const { templateDescription } = useDescriptionTemplate();
        apply((video) => ({ description: templateDescription(video) ?? video.description }));
      }
      patches.forEach((patch) => apply(() => patch));
    },
  };
}
