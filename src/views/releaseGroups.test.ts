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

describe("editing a release", () => {
  const ONE_RELEASE = FILES.map(() => "Night Drive");
  const header = () => wrapper.find('[data-testid="release-header"] button');
  const metadata = () => [...wrapper.vm.videoMetadata.values()] as any[];
  const type = async (selector: string, value: string) => {
    await wrapper.find(selector).setValue(value);
    await flushPromises();
  };

  async function toMetadata() {
    await openEp(ONE_RELEASE);
    await header().trigger("click");
    await wrapper.vm.selectImageFromFolder("/ep/cover.jpg");
    wrapper.vm.currentStep = "metadata";
    await flushPromises();
  }

  it("sets the image and the description once for every track", async () => {
    await toMetadata();

    await type("textarea", "From the EP");

    expect(metadata().map((m) => m.description)).toEqual(FILES.map(() => "From the EP"));
    expect(metadata().map((m) => m.title)).toEqual(["1", "2", "3"]);
    expect(wrapper.find('input[placeholder^="Enter video title"]').exists()).toBe(false);

    await wrapper.vm.start();
    await flushPromises();
    const [{ request }] = backend.called("create_bulk_videos");
    expect(request.image_inputs.map((i: any) => i.image_path)).toEqual(FILES.map(() => "/ep/cover.jpg"));
  });

  it("keeps what one track changed until it takes the release value again", async () => {
    await toMetadata();
    await type("textarea", "From the EP");

    wrapper.vm.selectAudioTrack(1);
    await flushPromises();
    await type("textarea", "Only this one");
    await header().trigger("click");
    await type("textarea", "Second edition");

    expect(metadata().map((m) => m.description)).toEqual(["Second edition", "Only this one", "Second edition"]);
    expect(wrapper.findAll('[data-testid="track-origin"]')[1].text()).toBe("description changed");

    wrapper.vm.selectAudioTrack(1);
    await flushPromises();
    await button("Use release value")!.trigger("click");

    expect(metadata()[1].description).toBe("Second edition");
    expect(wrapper.find('[data-testid="inherited-description"]').text()).toBe("From release");
  });

  it("goes back to the track when the edited release is ungrouped", async () => {
    await toMetadata();

    await button("Ungroup")!.trigger("click");
    await flushPromises();

    expect(wrapper.find('input[placeholder^="Enter video title"]').exists()).toBe(true);
  });
});
