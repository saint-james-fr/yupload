import { flushPromises } from "@vue/test-utils";
import { afterEach, describe, expect, it, vi } from "vitest";
import { emit } from "@tauri-apps/api/event";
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

const video = (i: number) => ({ videoPath: `/videos/${i}.mp4`, title: `${i}`, description: "", tags: [] }) as any;

describe("uploading existing videos", () => {
  it("records a video as soon as it is published, and leaves it out of the next run", async () => {
    const first = deferred<any>();
    const requests = [first, deferred<any>()];
    let history: any[] = [];
    backend = fakeBackend({
      upload_bulk_videos_to_youtube: () => requests.shift()!.promise,
      get_upload_history: () => history,
      save_upload_history: ({ uploads }) => (history = uploads),
    });
    const { result: flow } = await mountComposable(useVideoUploadFlow);
    flow.videos.value = [video(0), video(1)];
    const run = flow.uploadVideos();
    await flushPromises();
    await emit("youtube-upload-complete", { index: 0, video_path: "/videos/0.mp4", success: true, video_id: "yt0" });
    await flushPromises();
    expect(history.map((entry) => entry.youtubeVideoId)).toEqual(["yt0"]);

    first.reject("The network is down");
    await run;
    expect(flow.error.value).toContain("The network is down");
    expect(flow.videos.value.map((v) => v.youtubeVideoId)).toEqual(["yt0", undefined]);

    flow.uploadVideos();
    await flushPromises();
    const sent = backend.called("upload_bulk_videos_to_youtube")[1].request.videos;
    expect(sent.map((v: any) => v.video_path)).toEqual(["/videos/1.mp4"]);
    // Position 0 of this request is the second video.
    await emit("youtube-upload-start", { index: 0, video_path: "/videos/1.mp4" });
    expect(flow.uploadProgress.value.get(1)?.status).toBe("uploading");
    expect(flow.uploadProgress.value.has(0)).toBe(false);
  });

  it("cancels one video without ending the run", async () => {
    const upload = deferred<any>();
    backend = fakeBackend({ upload_bulk_videos_to_youtube: () => upload.promise });
    const { result: flow } = await mountComposable(useVideoUploadFlow);
    flow.videos.value = [video(0), video(1)];
    const run = flow.uploadVideos();
    await flushPromises();
    await flow.cancelItem("upload", 1);
    expect(backend.called("cancel_item")).toEqual([{ operationType: "youtube_upload", itemId: "1" }]);
    expect(flow.uploadProgress.value.get(1)?.message).toBe("Cancelled");
    expect(flow.isUploading.value).toBe(true);
    upload.resolve({ successful: [{ index: 0, video_id: "yt0" }], failed: [["/videos/1.mp4", "Cancelled"]] });
    await run;
    expect(flow.success.value).toBe("Uploaded 1 video(s), 1 failed");
  });

  it("does not start while YouTube would refuse a video, and adds a file once", async () => {
    backend = fakeBackend();
    const { result: flow } = await mountComposable(useVideoUploadFlow);
    await flow.addVideos(["/videos/a.mp4", "/videos/a.mp4"]);
    await flow.addVideos(["/videos/a.mp4"]);
    expect(flow.videos.value).toHaveLength(1);
    expect(flow.videos.value[0].privacyStatus).toBe("private");
    expect(flow.canUpload.value).toBe(true);
    flow.updateVideo("publishAt", "2020-01-01T10:00");
    expect(flow.uploadProblem.value).toBe("“a” is scheduled for a date in the past.");
    expect(flow.canUpload.value).toBe(false);
  });

  it("links a release to the video it was chosen for and keeps what the user wrote", async () => {
    backend = fakeBackend();
    const { result: flow } = await mountComposable(useVideoUploadFlow);
    await flow.addVideos(["/videos/a.mp4", "/videos/b.mp4"]);
    flow.updateVideo("description", "My own words");
    const link = flow.linkReleaseTo("/videos/a.mp4");
    await flow.selectVideo(1);
    link({ id: 7, title: "EP", artists: [{ name: "Ann (2)" }], labels: [], genres: ["House"], styles: [] } as any);
    const [a, b] = flow.videos.value;
    expect([a.discogsReleaseId, a.description, a.tags]).toEqual([7, "My own words", ["House", "Ann"]]);
    expect(b.discogsReleaseId).toBeNull();

    flow.toggleVideoForLinking(1);
    flow.applyReleaseToSelectedVideos();
    expect(flow.videos.value[1].description).toBe("Artists: Ann");
  });
});
