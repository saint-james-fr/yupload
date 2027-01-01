import { invoke } from "@tauri-apps/api/core";
import type { UploadHistoryEntry, VideoProcessingStatus } from "../types";

type StatusResult = {
  video_id: string;
  status: VideoProcessingStatus;
  checked_at: string;
  failure_reason?: string | null;
};

// The back end stores the whole list at once: a read and its write must not be mixed with another's.
let queue: Promise<unknown> = Promise.resolve();
const exclusive = <T>(work: () => Promise<T>): Promise<T> => {
  const run = queue.then(work);
  queue = run.catch(() => {});
  return run;
};

const read = () => invoke<UploadHistoryEntry[]>("get_upload_history");
const write = (uploads: UploadHistoryEntry[]) => invoke("save_upload_history", { uploads });

/** Adds the entries that are not stored yet. Throws when the history cannot be read or saved. */
export const addToHistory = (entries: UploadHistoryEntry[]) =>
  exclusive(async () => {
    const stored = await read();
    const known = new Set(stored.map((entry) => entry.youtubeVideoId).filter(Boolean));
    const added = entries.filter((entry) => !known.has(entry.youtubeVideoId));
    if (added.length > 0) await write([...stored, ...added]);
  });

/** Asks YouTube about these videos, then returns the stored history with its answers. */
export const refreshStatuses = async (videoIds: string[]) => {
  const results = videoIds.length
    ? await invoke<StatusResult[]>("check_video_processing_statuses", { videoIds })
    : [];
  return exclusive(async () => {
    const uploads = await read();
    if (results.length === 0) return uploads;
    for (const result of results) {
      const upload = uploads.find((entry) => entry.youtubeVideoId === result.video_id);
      if (!upload) continue;
      upload.processingStatus = result.status;
      upload.processingStatusCheckedAt = result.checked_at;
      upload.processingFailureReason = result.failure_reason;
    }
    await write(uploads);
    return uploads;
  });
};
