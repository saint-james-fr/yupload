import { emit } from "@tauri-apps/api/event";
import { flushPromises } from "@vue/test-utils";
import { afterEach, describe, expect, it, vi } from "vitest";
import { fakeBackend, mountComposable } from "../test/tauri";
import { useUnifiedUploadFlow } from "./useUnifiedUploadFlow";

let backend: ReturnType<typeof fakeBackend>;
afterEach(() => {
  backend.reset();
  vi.useRealTimers();
});

const AUDIO = ["/music/a.wav", "/music/b.wav"];

async function setupFlow(handlers: Parameters<typeof fakeBackend>[0] = {}) {
  backend = fakeBackend({
    get_audio_metadata: () => null,
    get_temp_dir: () => "/tmp/yupload",
    generate_image_preview: () => "data:image/png;base64,",
    check_video_processing_status: ({ videoId }) => ({
      video_id: videoId,
      status: "processing",
      checked_at: "2026-01-01T00:00:00Z",
    }),
    "plugin:dialog|open": () => AUDIO,
    ...handlers,
  });
  const { result: flow } = await mountComposable(useUnifiedUploadFlow);
  await flow.selectAudioFiles();
  for (const path of AUDIO) {
    flow.audioImagePairs.value.set(path, { audioPath: path, imagePath: "/img/cover.jpg", imageUrl: null, usePrevious: false });
  }
  await flushPromises();
  return flow;
}

describe("useUnifiedUploadFlow", () => {
  it("uploads every created video and saves it to the history", async () => {
    const flow = await setupFlow({
      create_bulk_videos: async () => {
        for (const [index] of AUDIO.entries()) {
          await emit("video-progress-complete", { index, success: true, output_file: `/tmp/yupload/${index}.mp4` });
        }
        return { successful: ["/tmp/yupload/0.mp4", "/tmp/yupload/1.mp4"], failed: [] };
      },
      upload_bulk_videos_to_youtube: ({ request }) => ({
        successful: request.videos.map((v: any, index: number) => ({ index, video_id: v.title, video_url: `https://youtu.be/${v.title}` })),
        failed: [],
      }),
    });

    await flow.createAndUpload();
    await flushPromises();

    const uploaded = backend.called("upload_bulk_videos_to_youtube").flatMap((a) => a.request.videos);
    expect(uploaded.map((v: any) => v.title)).toEqual(["a", "b"]);
    const saved = backend.called("save_upload_history").flatMap((a) => a.uploads);
    expect(saved.map((u: any) => u.title)).toContain("a");
    const cleaned = backend.called("cleanup_temp_videos")[0].paths;
    expect([...new Set(cleaned)]).toEqual(["/tmp/yupload/0.mp4", "/tmp/yupload/1.mp4"]);
  });
});
