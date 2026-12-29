import { flushPromises } from "@vue/test-utils";
import { afterEach, describe, expect, it, vi } from "vitest";
import { deferred, fakeBackend, mountComposable } from "../test/tauri";
import { useVideoUploadFlow } from "./useVideoUploadFlow";

let backend: ReturnType<typeof fakeBackend>;
afterEach(() => backend.reset());

describe("cancelling an upload of existing videos", () => {
  it("stays busy until the upload in flight returns, then reports what was published", async () => {
    const upload = deferred<any>();
    backend = fakeBackend({ upload_bulk_videos_to_youtube: () => upload.promise });
    const { result: flow } = await mountComposable(useVideoUploadFlow);
    flow.videos.value = [0, 1].map((i) => ({ videoPath: `/videos/${i}.mp4`, title: `${i}`, tags: [] }) as any);
    vi.spyOn(console, "error").mockImplementation(() => {});
    const run = flow.uploadVideos();
    await flushPromises();

    await flow.cancelOperation("upload");
    expect(flow.isUploading.value).toBe(true);
    expect(backend.called("cancel_operation")[0]).toEqual({ operationType: "youtube_upload" });

    upload.resolve({
      successful: [{ video_id: "yt0", video_url: "https://youtu.be/yt0" }],
      failed: [["/videos/1.mp4", "Cancelled"]],
    });
    await run;

    expect(flow.isUploading.value).toBe(false);
    expect(flow.error.value).toBe("Upload cancelled. 1 video(s) had already been uploaded.");
    expect(backend.called("upload_bulk_videos_to_youtube")).toHaveLength(1);
  });
});
