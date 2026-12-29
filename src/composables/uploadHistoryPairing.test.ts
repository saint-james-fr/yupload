import { emit } from "@tauri-apps/api/event";
import { flushPromises } from "@vue/test-utils";
import { afterEach, describe, expect, it } from "vitest";
import { deferred, fakeBackend, mountComposable } from "../test/tauri";
import { useUnifiedUploadFlow } from "./useUnifiedUploadFlow";

const AUDIO = ["/music/a.wav", "/music/b.wav", "/music/c.wav", "/music/d.wav"];

let backend: ReturnType<typeof fakeBackend>;
afterEach(() => backend.reset());

describe("upload history", () => {
  it("keeps each video's own title when an earlier one of the batch fails", async () => {
    // The first video is sent alone; holding it lets the next three form one batch.
    const firstUpload = deferred<void>();
    const batches: string[][] = [];
    let history: any[] = [];
    backend = fakeBackend({
      get_audio_metadata: () => null,
      get_upload_history: () => history,
      save_upload_history: ({ uploads }) => void (history = uploads),
      get_temp_dir: () => "/tmp/yupload",
      generate_image_preview: () => "data:image/png;base64,",
      check_video_processing_status: ({ videoId }) => ({ video_id: videoId, status: "processing" }),
      "plugin:dialog|open": () => AUDIO,
      create_bulk_videos: async () => {
        for (const index of AUDIO.keys()) {
          await emit("video-progress-complete", { index, success: true, output_file: `/tmp/yupload/${index}.mp4` });
        }
        return { successful: AUDIO.map((_, i) => `/tmp/yupload/${i}.mp4`), failed: [] };
      },
      upload_bulk_videos_to_youtube: async ({ request }) => {
        batches.push(request.videos.map((v: any) => v.title));
        if (batches.length === 1) await firstUpload.promise;
        const results = request.videos.map((v: any, index: number) => ({
          index,
          video_id: `id-${v.title}`,
          video_url: `https://youtu.be/id-${v.title}`,
        }));
        return {
          successful: results.filter((r: any) => r.video_id !== "id-b"),
          failed: request.videos.filter((v: any) => v.title === "b").map((v: any) => [v.video_path, "quota"]),
        };
      },
    });
    const { result: flow } = await mountComposable(useUnifiedUploadFlow);
    await flow.selectAudioFiles();
    for (const path of AUDIO) {
      flow.audioImagePairs.value.set(path, { audioPath: path, imagePath: "/img/cover.jpg", imageUrl: null, usePrevious: false });
    }
    await flushPromises();

    const run = flow.createAndUpload();
    await flushPromises();
    firstUpload.resolve();
    await run;
    await flushPromises();
    expect(batches).toEqual([["a"], ["b", "c", "d"]]);

    expect(history.map((u: any) => [u.youtubeVideoId, u.title]).sort()).toEqual([
      ["id-a", "a"],
      ["id-c", "c"],
      ["id-d", "d"],
    ]);
  });
});
