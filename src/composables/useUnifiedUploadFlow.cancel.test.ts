import { emit } from "@tauri-apps/api/event";
import { flushPromises } from "@vue/test-utils";
import { afterEach, describe, expect, it, vi } from "vitest";
import { deferred, fakeBackend, mountComposable } from "../test/tauri";
import { useUnifiedUploadFlow } from "./useUnifiedUploadFlow";

let backend: ReturnType<typeof fakeBackend>;
afterEach(() => {
  backend.reset();
  vi.useRealTimers();
});

const AUDIO = [0, 1, 2, 3, 4].map((i) => `/music/${i}.wav`);

/** A run with 5 tracks, FFmpeg and uploads held until the test releases them. */
async function startRun() {
  vi.useFakeTimers();
  const creation = deferred<{ successful: string[]; failed: [string, string][] }>();
  const uploads: Array<ReturnType<typeof deferred<any>> & { titles: string[] }> = [];
  backend = fakeBackend({
    "plugin:dialog|open": () => AUDIO,
    get_audio_metadata: () => null,
    get_temp_dir: () => "/tmp/yupload",
    generate_image_preview: () => "data:,",
    check_video_processing_status: ({ videoId }) => ({ video_id: videoId, status: "processing", checked_at: "" }),
    create_bulk_videos: () => creation.promise,
    upload_bulk_videos_to_youtube: ({ request }) => {
      const upload = Object.assign(deferred<any>(), { titles: request.videos.map((v: any) => v.title) });
      uploads.push(upload);
      return upload.promise;
    },
  });
  const { result: flow } = await mountComposable(useUnifiedUploadFlow);
  await flow.selectAudioFiles();
  for (const path of AUDIO) {
    flow.audioImagePairs.value.set(path, { audioPath: path, imagePath: "/img.jpg", imageUrl: null, usePrevious: false });
  }
  const run = flow.createAndUpload();
  await flushPromises();

  return {
    flow,
    creation,
    uploads,
    async encoded(...indexes: number[]) {
      for (const index of indexes) {
        await emit("video-progress-complete", { index, success: true, output_file: `/tmp/yupload/${index}.mp4` });
      }
      await flushPromises();
    },
    async published(i: number) {
      for (const index of uploads[i].titles.keys()) {
        await emit("youtube-upload-complete", { index, success: true });
      }
      uploads[i].resolve({
        successful: uploads[i].titles.map((t, index) => ({ index, video_id: `yt${t}`, video_url: `https://youtu.be/yt${t}` })),
        failed: [],
      });
      await flushPromises();
    },
    async finish() {
      await vi.advanceTimersByTimeAsync(1000);
      await run;
    },
  };
}

describe("cancelling a unified upload", () => {
  it("during normalization stops the backend run and uploads nothing", async () => {
    const run = await startRun();

    await run.flow.cancelOperation("normalize");
    expect(backend.called("cancel_operation").map((a) => a.operationType)).toContain("bulk_video_creation");
    await run.encoded(0, 1);
    run.creation.reject("Failed to normalize audio files: Operation cancelled");
    await run.finish();

    expect(run.uploads).toHaveLength(0);
    expect(run.flow.currentStep.value).toBe("options");
    expect(run.flow.error.value).toBe("Operation cancelled");
  });

  it("during encoding keeps the upload in flight, saves it, and starts no other", async () => {
    const run = await startRun();
    await run.encoded(0);

    await run.flow.cancelOperation("videos");
    await run.encoded(1);
    run.creation.reject("Operation cancelled");
    await flushPromises();

    // Still busy: the request in flight has not come back yet.
    expect(run.flow.canCreateAndUpload.value).toBe(false);
    expect(run.flow.error.value).toContain("already in progress will still finish");
    expect(backend.called("cleanup_temp_videos")).toHaveLength(0);

    await run.published(0);
    await run.finish();

    expect(run.uploads).toHaveLength(1);
    expect(backend.called("save_upload_history")[0].uploads.map((u: any) => u.title)).toEqual(["0"]);
    expect(backend.called("cleanup_temp_videos")[0].paths).toEqual(["/tmp/yupload/0.mp4", "/tmp/yupload/1.mp4"]);
    expect(run.flow.canCreateAndUpload.value).toBe(true);
  });

  it("during upload with more than 3 queued videos sends nothing more", async () => {
    const run = await startRun();
    await run.encoded(0, 1, 2, 3, 4);
    await run.published(0);
    expect(run.uploads[1].titles).toEqual(["1", "2", "3"]);

    await run.flow.cancelOperation("upload");
    run.creation.resolve({ successful: [], failed: [] });
    await run.published(1);
    await run.finish();

    expect(run.uploads).toHaveLength(2);
  });

  it("one queued or in-flight video cancels that video, past the third one too", async () => {
    const run = await startRun();
    await run.encoded(0, 1, 2, 3, 4);

    await run.flow.cancelItem("upload", 4);
    expect(backend.called("cancel_item")).toHaveLength(0); // never left the front end

    await run.published(0); // next request carries tracks 1, 2 and 3
    await run.flow.cancelItem("upload", 3);
    expect(backend.called("cancel_item")[0]).toEqual({ operationType: "youtube_upload", itemId: "2" });

    run.creation.resolve({ successful: [], failed: [] });
    await run.published(1);
    await run.finish();

    expect(run.uploads.flatMap((u) => u.titles)).not.toContain("4");
  });

  it("one video being encoded does not upload it even if FFmpeg finishes", async () => {
    const run = await startRun();

    await run.flow.cancelItem("videos", 3);
    await run.encoded(3);
    expect(run.uploads).toHaveLength(0);

    await run.encoded(0);
    run.creation.resolve({ successful: [], failed: [["/music/3.wav", "Cancelled"]] });
    await run.published(0);
    await run.finish();

    expect(run.flow.error.value).toBeNull();
    expect(run.flow.success.value).toBe("Successfully uploaded 1 video(s)!");
  });
});
