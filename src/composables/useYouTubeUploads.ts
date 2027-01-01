import { ref } from "vue";
import { invoke } from "@tauri-apps/api/core";
import type { BulkVideoUploadResult, VideoMetadataItem } from "../types";
import { useBackendEvents } from "../lib/events";
import { CANCELLED, isSessionExpired, recordUpload, toUploadRequest, type Progress } from "../lib/uploads";

export type Upload = {
  /** Position of the track on the screen. */
  index: number;
  /** The file the user added, which identifies the track even if the list changes. */
  source: string;
  videoPath: string;
  /** As it is sent: later edits must not change what the history says. */
  metadata: VideoMetadataItem;
};

type Published = { youtubeVideoId: string; youtubeUrl: string };

/**
 * Sends videos to YouTube and records each one as soon as it is published: a crash, a cancel or
 * a failure further on must not lose it.
 */
export function useYouTubeUploads(on: {
  published: (source: string, video: Published) => void;
  sessionExpired: () => void;
}) {
  const progress = ref<Map<number, Progress>>(new Map());
  /** Set when a published video could not be written to the history. */
  const historyError = ref<string | null>(null);
  /** The request in flight. The back end names its videos by their position in it. */
  let sent: Upload[] = [];

  const settle = (upload: Upload, error?: string | null, warning?: string | null) => {
    if (error && isSessionExpired(error)) on.sessionExpired();
    const item = progress.value.get(upload.index);
    if (!item) return;
    item.status = error ? "failed" : "completed";
    item.progress = error ? 0 : 100;
    item.message = error || warning || "Upload complete!";
    item.error = error || undefined;
    item.warning = warning || undefined;
  };

  const publish = async (upload: Upload, videoId: string) => {
    on.published(upload.source, {
      youtubeVideoId: videoId,
      youtubeUrl: `https://www.youtube.com/watch?v=${videoId}`,
    });
    try {
      await recordUpload(videoId, upload.metadata);
    } catch (err) {
      console.error("Failed to save upload history:", err);
      historyError.value = `The upload history could not be saved: ${err}`;
    }
  };

  // Only the screen with a request in flight knows these videos.
  const inFlight = (data: { index: number; video_path?: string }) =>
    data.video_path ? sent.find((upload) => upload.videoPath === data.video_path) : sent[data.index];

  const listening = useBackendEvents({
    "youtube-upload-start": (data) => {
      const upload = inFlight(data);
      if (upload) progress.value.set(upload.index, { progress: 0, message: "Starting upload...", status: "uploading" });
    },
    "youtube-upload-progress": (data) => {
      const upload = inFlight(data);
      const item = upload && progress.value.get(upload.index);
      if (item) Object.assign(item, { progress: data.progress, message: data.message, status: "uploading" });
    },
    "youtube-upload-complete": (data) => {
      const upload = inFlight(data);
      if (!upload) return;
      settle(upload, data.success ? null : data.error || "Upload failed", data.warning);
      if (data.success && data.video_id) void publish(upload, data.video_id);
    },
  });

  /** One request. Resolves when every video in it is published and recorded, or has failed. */
  const send = async (uploads: Upload[], forcePrivate = false) => {
    sent = uploads;
    try {
      const result = await invoke<BulkVideoUploadResult>("upload_bulk_videos_to_youtube", {
        request: { videos: uploads.map((u) => toUploadRequest(u.videoPath, u.metadata, forcePrivate)) },
      });
      for (const [position, video] of result.successful.entries()) {
        const upload = uploads[video.index ?? position];
        if (!upload) continue;
        settle(upload, null, video.warning);
        await publish(upload, video.video_id);
      }
      for (const [videoPath, error] of result.failed) {
        const upload = uploads.find((u) => u.videoPath === videoPath);
        if (upload) settle(upload, error);
      }
      return result;
    } catch (err) {
      const message = /cancelled/i.test(String(err)) ? CANCELLED : String(err);
      for (const upload of uploads) {
        if (progress.value.get(upload.index)?.status !== "completed") settle(upload, message);
      }
      throw err;
    } finally {
      sent = [];
    }
  };

  /** Cancels one video. The one being sent may still end up published, so its answer is awaited. */
  const cancel = async (index: number) => {
    const position = sent.findIndex((upload) => upload.index === index);
    if (position !== -1) {
      await invoke("cancel_item", { operationType: "youtube_upload", itemId: String(position) });
    }
    const item = progress.value.get(index);
    if (item?.status === "pending") Object.assign(item, { status: "failed", message: CANCELLED, progress: 0 });
    else if (item?.status === "uploading") item.message = "Cancelling…";
  };

  return { progress, historyError, listening, send, cancel };
}
