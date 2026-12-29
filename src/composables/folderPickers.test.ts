import { flushPromises } from "@vue/test-utils";
import { afterEach, describe, expect, it } from "vitest";
import { fakeBackend, mountComposable } from "../test/tauri";
import { useOutputFolder } from "./useOutputFolder";
import { useUnifiedUploadFlow } from "./useUnifiedUploadFlow";

const PREFS = {
  description_template_blocks: [{ id: "a", type: "tag", enabled: true, tagKey: "artist" }],
  preferred_audio_input_path: "/crate",
  preferred_video_output_path: "/videos",
  preferred_audio_output_path: "/exports",
  last_video_output: "/somewhere/else",
  last_audio_export_output: "/old/export",
  last_image_source: "/covers",
};

let backend: ReturnType<typeof fakeBackend>;
afterEach(() => backend.reset());

async function setup(picked: string | string[] | ((options: any) => unknown)) {
  backend = fakeBackend({
    get_app_preferences: () => PREFS,
    get_audio_metadata: () => null,
    list_folder_contents: () => ({ audios: [], images: [], videos: [] }),
    "plugin:dialog|open": ({ options }) => (typeof picked === "function" ? picked(options) : picked),
  });
  const { result: flow } = await mountComposable(useUnifiedUploadFlow);
  return flow;
}

const dialogDefaults = () => backend.called("plugin:dialog|open").map((a) => a.options.defaultPath);
const saved = () => backend.called("set_app_preferences").slice(-1)[0]?.prefs;

describe("default folders", () => {
  it("fills the output folders from Settings, not from the last run", async () => {
    const flow = await setup([]);
    expect(flow.outputFolder.value).toBe("/videos");
    expect(flow.audioExportFolder.outputFolder.value).toBe("/exports");
  });

  it("opens the audio pickers in the configured audio folder", async () => {
    const flow = await setup(["/music/a.wav"]);
    await flow.selectAudioFiles();
    await flushPromises();
    expect(dialogDefaults()).toEqual(["/crate"]);
    expect(saved().last_audio_source).toBe("/music/");
  });

  it("does not turn the audio source folder into the video output folder", async () => {
    const flow = await setup("/music/release");
    await flow.selectFolder();
    await flushPromises();
    expect(saved().last_audio_source).toBe("/music/release");
    expect(saved().last_video_output).toBe("/somewhere/else");
    expect(flow.outputFolder.value).toBe("/videos");
  });

  it("opens the image picker in the last image folder and remembers the new one", async () => {
    const flow = await setup((options) => (options.multiple ? ["/music/a.wav"] : "/art/cover.jpg"));
    await flow.selectAudioFiles();
    await flow.selectImageFile();
    await flushPromises();
    expect(dialogDefaults()).toEqual(["/crate", "/covers"]);
    expect(saved().last_image_source).toBe("/art/");
  });

  it("saves a folder picked on the Settings screen as the configured one", async () => {
    await setup("/new/videos");
    const { result: field } = await mountComposable(() => useOutputFolder({ preferred: "preferred_video_output_path" }));
    await field.selectFolder();
    expect(dialogDefaults()).toEqual(["/videos"]);
    expect(saved().preferred_video_output_path).toBe("/new/videos");
  });
});
