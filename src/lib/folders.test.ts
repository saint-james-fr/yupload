import { describe, expect, it } from "vitest";
import { FOLDERS, folderFor, folderOf } from "./folders";

describe("folderFor", () => {
  it("prefers the folder configured in Settings", () => {
    const prefs = { preferred_video_output_path: "/videos", last_video_output: "/tmp/last" };
    expect(folderFor(FOLDERS.videoOutput, prefs)).toBe("/videos");
  });

  it("falls back to the last folder used for the same kind of file", () => {
    expect(folderFor(FOLDERS.imageSource, { last_image_source: "/covers" })).toBe("/covers");
  });

  it("never borrows the folder of another kind", () => {
    const prefs = { last_audio_source: "/music", preferred_audio_input_path: "/crate" };
    expect(folderFor(FOLDERS.videoOutput, prefs)).toBeUndefined();
    expect(folderFor(FOLDERS.imageSource, prefs)).toBeUndefined();
  });

  it("leaves the system default when nothing is known", () => {
    expect(folderFor(FOLDERS.audioSource, null)).toBeUndefined();
  });
});

describe("folderOf", () => {
  it.each([
    ["/music/label/a.wav", "/music/label/"],
    ["/a.wav", "/"],
    ["C:\\a.wav", "C:\\"],
    ["D:\\music\\a.wav", "D:\\music\\"],
  ])("%s is in %s", (file, folder) => expect(folderOf(file)).toBe(folder));
});
