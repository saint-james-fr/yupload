import { flushPromises, mount, type VueWrapper } from "@vue/test-utils";
import { afterEach, describe, expect, it } from "vitest";
import { fakeBackend } from "../test/tauri";
import UnifiedUploadPage from "./UnifiedUploadPage.vue";

let backend: ReturnType<typeof fakeBackend>;
let wrapper: VueWrapper<any>;
afterEach(() => {
  wrapper.unmount();
  backend.reset();
});

const FILES = ["/ep/1.wav", "/ep/2.wav", "/ep/3.wav"];

async function openEp(albums: Array<string | null> = ["Night Drive", "Night Drive", null]) {
  backend = fakeBackend({
    get_audio_metadata: ({ audioPath }) => ({
      artist: null,
      title: null,
      album: albums[FILES.indexOf(audioPath)],
      image_data_url: null,
    }),
    "plugin:dialog|open": () => FILES,
    generate_image_preview: () => "data:,",
  });
  wrapper = mount(UnifiedUploadPage, { attachTo: document.body });
  await flushPromises();
  await wrapper.vm.selectAudioFiles();
  await flushPromises();
}

const headers = () => wrapper.findAll('[data-testid="release-header"]').map((h) => h.text());
const button = (text: string) => wrapper.findAll("button").find((b) => b.text() === text);

describe("releases in the track list", () => {
  it("shows a header above the tracks sharing an album, and ungroups them", async () => {
    await openEp();
    expect(headers()).toHaveLength(1);
    expect(headers()[0]).toContain("Night Drive2 tracks");

    await button("Ungroup")!.trigger("click");

    expect(headers()).toEqual([]);
  });

  it("groups the selected tracks, and takes one out again", async () => {
    await openEp([null, null, null]);
    for (const box of wrapper.findAll('input[aria-label^="Select "]')) await box.trigger("change");

    await button("Group selected")!.trigger("click");
    expect(headers()[0]).toContain("3 tracks");

    await wrapper.find('input[aria-label="Select 3.wav"]').trigger("change");
    await button("Remove from release")!.trigger("click");
    expect(headers()[0]).toContain("2 tracks");
  });
});
