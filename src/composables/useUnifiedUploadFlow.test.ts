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

const AUDIO = ["/music/a.wav", "/music/b.wav"];

async function setupFlow(handlers: Parameters<typeof fakeBackend>[0] = {}) {
  backend = fakeBackend({
    get_audio_metadata: () => null,
    get_temp_dir: () => "/tmp/yupload",
    generate_image_preview: () => "data:image/png;base64,",
    "plugin:dialog|open": () => AUDIO,
    ...handlers,
  });
  const { result: flow } = await mountComposable(useUnifiedUploadFlow);
  await flow.selectAudioFiles();
  for (const path of AUDIO) {
    flow.audioImagePairs.value.set(path, { audioPath: path, imagePath: "/img/cover.jpg", imageUrl: null });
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
        return { created: [[0, "/tmp/yupload/0.mp4"], [1, "/tmp/yupload/1.mp4"]], failed: [] };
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

  it("leaves out what is already on YouTube when it runs again, and maps the new request to the right tracks", async () => {
    let attempt = 0;
    const flow = await setupFlow({
      // No event at all: the result of the command is enough.
      create_bulk_videos: ({ request }) => ({
        created: request.audio_paths.map((_: string, i: number) => [i, `/tmp/yupload/${attempt++}.mp4`]),
        failed: [],
      }),
      upload_bulk_videos_to_youtube: ({ request }) => ({
        successful: request.videos.flatMap((v: any, index: number) =>
          v.title === "b" && attempt === 2 ? [] : [{ index, video_id: `yt-${v.title}` }],
        ),
        failed: request.videos.flatMap((v: any) => (v.title === "b" && attempt === 2 ? [[v.video_path, "quota"]] : [])),
      }),
    });
    await flow.createAndUpload();
    expect(flow.error.value).toBe("Uploaded 1 video(s), 1 upload(s) failed");
    expect(flow.pendingTracks.value.map((t) => t.path)).toEqual(["/music/b.wav"]);

    await flow.createAndUpload();
    expect(backend.called("create_bulk_videos")[1].request.audio_paths).toEqual(["/music/b.wav"]);
    expect([...flow.uploadProgresses.value].map(([index, p]) => [index, p.status])).toEqual([[1, "completed"]]);
    expect(flow.success.value).toBe("Successfully uploaded 1 video(s)!");
    expect(flow.canCreateAndUpload.value).toBe(false);
  });

  it("uploads and records what the batch was when it started", async () => {
    const flow = await setupFlow({
      create_bulk_videos: () => {
        flow.selectAudioTrack(0);
        flow.updateVideoMetadata("title", "Changed during the run");
        return { created: [[0, "/tmp/yupload/0.mp4"]], failed: [["/music/b.wav", "disk full"]] };
      },
      upload_bulk_videos_to_youtube: () => ({ successful: [{ index: 0, video_id: "yt" }], failed: [] }),
    });
    await flow.createAndUpload();
    expect(backend.called("upload_bulk_videos_to_youtube")[0].request.videos[0].title).toBe("a");
    expect(backend.called("save_upload_history")[0].uploads[0].title).toBe("a");
    expect(flow.error.value).toBe("Uploaded 1 video(s), 1 video(s) could not be created");
  });

  it("stops when the YouTube session has expired", async () => {
    const flow = await setupFlow({
      create_bulk_videos: () => ({ created: [[0, "/tmp/yupload/0.mp4"], [1, "/tmp/yupload/1.mp4"]], failed: [] }),
      upload_bulk_videos_to_youtube: () => {
        throw new Error("Your YouTube connection has expired");
      },
    });
    vi.spyOn(console, "error").mockImplementation(() => {});
    await flow.createAndUpload();
    expect(backend.called("upload_bulk_videos_to_youtube")).toHaveLength(1);
    expect(flow.youtube.isAuthenticated.value).toBe(false);
    expect(flow.error.value).toContain("Please reconnect your YouTube account in Settings.");
    expect([...flow.uploadProgresses.value.values()].map((p) => p.status)).toEqual(["failed", "failed"]);
  });

  it("links a release to the track it was chosen for, whatever is selected when it loads", async () => {
    const release = deferred<any>();
    const flow = await setupFlow({ check_discogs_auth: () => true, get_discogs_release: () => release.promise });
    flow.selectAudioTrack(0);
    const chosen = flow.selectDiscogsReleaseForImage({ id: 7 } as any);
    flow.selectAudioTrack(1);
    release.resolve({ id: 7, title: "EP", artists: [], labels: [], genres: ["House"], styles: [], images: [{ uri: "https://i/1" }] });
    await chosen;
    const linked = AUDIO.map((path) => flow.videoMetadata.value.get(path)!.discogsReleaseId);
    expect(linked).toEqual([7, null]);
    expect(flow.discogsImages.value).toEqual([]);
  });

  it("adds a file once and keeps the preview of the track that is shown", async () => {
    const previews: Record<string, ReturnType<typeof deferred<string>>> = {};
    const flow = await setupFlow({
      generate_image_preview: ({ args }) => (previews[args.imagePath] = deferred<string>()).promise,
    });
    await flow.addAudioFiles([...AUDIO, AUDIO[0]]);
    expect(flow.audioTracks.value).toHaveLength(2);

    flow.selectAudioTrack(0);
    flow.selectImageFromFolder("/img/slow.jpg");
    await flushPromises();
    flow.selectAudioTrack(1);
    flow.selectImageFromFolder("/img/fast.jpg");
    await flushPromises();
    previews["/img/fast.jpg"].resolve("data:fast");
    previews["/img/slow.jpg"].resolve("data:slow");
    await flushPromises();
    expect(flow.previewImage.value).toBe("data:fast");
    flow.selectAudioTrack(0);
    expect(flow.previewImage.value).toBe("data:slow");
  });
});
