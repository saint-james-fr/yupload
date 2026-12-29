import { emit } from "@tauri-apps/api/event";
import { flushPromises } from "@vue/test-utils";
import { afterEach, describe, expect, it } from "vitest";
import { fakeBackend, mountComposable } from "../test/tauri";
import { useUnifiedUploadFlow } from "./useUnifiedUploadFlow";

let backend: ReturnType<typeof fakeBackend>;
afterEach(() => backend.reset());

describe("normalization problems", () => {
  it("tells the user when a normalized file could not be exported", async () => {
    backend = fakeBackend({
      get_audio_metadata: () => null,
      get_temp_dir: () => "/tmp/yupload",
      generate_image_preview: () => "data:image/png;base64,",
      check_video_processing_status: ({ videoId }) => ({ video_id: videoId, status: "processing" }),
      "plugin:dialog|open": () => ["/music/a.wav"],
      create_bulk_videos: async () => {
        await emit("video-progress-complete", { index: 0, success: true, output_file: "/tmp/yupload/0.mp4" });
        return { successful: ["/tmp/yupload/0.mp4"], failed: [], failed_exports: [["/music/a.wav", "disk full"]] };
      },
      upload_bulk_videos_to_youtube: async () => {
        await emit("youtube-upload-complete", { index: 0, success: true, video_id: "id-a" });
        return { successful: [{ index: 0, video_id: "id-a", video_url: "https://youtu.be/id-a" }], failed: [] };
      },
    });
    const { result: flow } = await mountComposable(useUnifiedUploadFlow);
    await flow.selectAudioFiles();
    flow.audioImagePairs.value.set("/music/a.wav", { audioPath: "/music/a.wav", imagePath: "/img/c.jpg", imageUrl: null, usePrevious: false });
    await flushPromises();

    await flow.createAndUpload();

    expect(flow.error.value).toBe("Uploaded 1 video(s), 1 audio export(s) failed (disk full)");
  });
});
