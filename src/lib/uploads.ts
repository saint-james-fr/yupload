/** What the two upload screens share: the request, its limits, the progress and the history. */
import { addToHistory } from "../composables/useUploadHistory";
import type { PipelineItem, StepStatus, VideoMetadataItem } from "../types";
import { MAX_DESCRIPTION_LENGTH, MAX_TAGS_LENGTH, MAX_TITLE_LENGTH } from "./constants";

export const SESSION_EXPIRED = "Your YouTube connection has expired. Please reconnect your YouTube account in Settings.";

/** The account must be connected again: every other upload would fail too. */
export const isSessionExpired = (error: unknown) =>
  /connection has expired|reconnect your youtube account|invalid_grant|token expired/i.test(String(error));

/** YouTube counts characters, not UTF-16 units. */
export const characters = (text: string) => [...text].length;

/** YouTube counts the separators, and the quotes it puts around a tag that contains a space. */
export const tagsLength = (tags: string[]) =>
  Math.max(0, tags.length - 1) + tags.reduce((sum, tag) => sum + characters(tag) + (tag.includes(" ") ? 2 : 0), 0);

/** The value of a `datetime-local` field, which is what `publishAt` holds. */
export const localMinutes = (date: Date) =>
  new Date(date.getTime() - date.getTimezoneOffset() * 60_000).toISOString().slice(0, 16);

export const isPast = (date: string | null | undefined) => !!date && new Date(date).getTime() <= Date.now();

/** Why YouTube would refuse this video, found before any rendering. The back end checks again. */
export function metadataProblem(video: VideoMetadataItem): string | null {
  const { title = "", description = "", tags = [] } = video;
  if (!title.trim()) return "has no title";
  if (characters(title) > MAX_TITLE_LENGTH) return `has a title longer than ${MAX_TITLE_LENGTH} characters`;
  if (characters(description) > MAX_DESCRIPTION_LENGTH) {
    return `has a description longer than ${MAX_DESCRIPTION_LENGTH} characters`;
  }
  if (/[<>]/.test(title + description)) return "has a < or > in its title or description, which YouTube refuses";
  if (tagsLength(tags) > MAX_TAGS_LENGTH) return `has more than ${MAX_TAGS_LENGTH} characters of tags`;
  // YouTube publishes at once when the date is in the past.
  if (video.privacyStatus === "private" && isPast(video.publishAt)) return "is scheduled for a date in the past";
  return null;
}

export const toUploadRequest = (videoPath: string, video: VideoMetadataItem, forcePrivate = false) => ({
  video_path: videoPath,
  title: video.title,
  description: video.description,
  tags: video.tags,
  category_id: video.categoryId,
  privacy_status: forcePrivate || video.privacyStatus === "draft" ? "private" : video.privacyStatus,
  self_declared_made_for_kids: video.selfDeclaredMadeForKids,
  publish_at:
    video.privacyStatus === "private" && video.publishAt ? new Date(video.publishAt).toISOString() : undefined,
  playlist_id: video.playlistId || undefined,
});

/** Writes a published video to the history. The History screen asks YouTube for its status. */
export const recordUpload = (videoId: string, video: VideoMetadataItem) => {
  const release = video.discogsRelease;
  return addToHistory([
    {
      id: crypto.randomUUID(),
      title: video.title || videoId,
      youtubeVideoId: videoId,
      youtubeUrl: `https://www.youtube.com/watch?v=${videoId}`,
      discogsReleaseId: release?.id ?? null,
      discogsReleaseUrl: release ? release.uri || `https://www.discogs.com/release/${release.id}` : null,
      discogsReleaseTitle: release?.title ?? null,
      uploadedAt: new Date().toISOString(),
      processingStatus: "uploaded",
    },
  ]);
};

export const CANCELLED = "Cancelled";

export type Progress = {
  progress: number;
  message: string;
  status: "pending" | "processing" | "uploading" | "completed" | "failed";
  error?: string;
  /** Done, but something asked for besides did not work. */
  warning?: string;
};

/** A phase is over when nothing is left to do, whether or not everything worked. */
export function phaseStatus(items: Iterable<Progress>): StepStatus {
  const all = [...items];
  if (all.length === 0) return "pending";
  if (all.some((item) => item.status !== "completed" && item.status !== "failed")) return "active";
  if (all.some((item) => item.status === "completed")) return "done";
  return all.every((item) => item.message === CANCELLED) ? "cancelled" : "failed";
}

/** Said while it goes on only: the counter tells the rest. */
export const uploadingLabel = (status: StepStatus, total: number) =>
  status === "active" ? `Uploading ${total} video${total === 1 ? "" : "s"}…` : undefined;

const STEP: Record<Progress["status"], StepStatus> = {
  pending: "pending",
  processing: "active",
  uploading: "active",
  completed: "done",
  failed: "failed",
};

/** The rows of a phase, in track order. */
export const pipelineItems = (
  items: Map<number, Progress>,
  working: (item: Progress) => string,
  describe: (index: number) => Pick<PipelineItem, "name" | "thumbnailUrl">,
): PipelineItem[] =>
  [...items.entries()]
    .sort(([a], [b]) => a - b)
    .map(([index, item]) => {
      const cancelled = item.status === "failed" && item.message === CANCELLED;
      const waiting = item.status === "pending";
      return {
        id: index,
        ...describe(index),
        status: cancelled ? "cancelled" : STEP[item.status],
        progress: item.progress,
        // The error has its own line.
        message: cancelled || waiting || item.error ? undefined : item.message,
        stepLabel: cancelled ? CANCELLED : item.status === "failed" ? "Failed" : item.status === "completed" ? "Done" : waiting ? "Waiting..." : working(item),
        error: cancelled ? undefined : item.error,
      };
    });
