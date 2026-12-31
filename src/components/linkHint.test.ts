import { flushPromises, mount, type VueWrapper } from "@vue/test-utils";
import { afterEach, describe, expect, it } from "vitest";
import { fakeBackend } from "../test/tauri";
import VideoMetadataEditor from "./VideoMetadataEditor.vue";

let backend: ReturnType<typeof fakeBackend>;
let wrapper: VueWrapper<any>;
afterEach(() => {
  wrapper.unmount();
  backend.reset();
});

async function edit(description: string) {
  backend = fakeBackend();
  wrapper = mount(VideoMetadataEditor, {
    props: {
      metadata: { title: "t", description, tags: [], categoryId: "10", privacyStatus: "private", discogsRelease: null } as any,
      playlists: [],
    },
  });
  await flushPromises();
  return wrapper.find('[data-testid="link-hint"]');
}

describe("description link hint", () => {
  it.each(["Out now: https://www.discogs.com/release/1", "Buy it on www.example.com"])(
    "warns when the description holds a link (%s)",
    async (description) => {
      expect((await edit(description)).text()).toContain("advanced features");
    },
  );

  it("says nothing without a link", async () => {
    expect((await edit("Out now on vinyl.")).exists()).toBe(false);
  });

  it("opens YouTube's help page without leaving the screen", async () => {
    const hint = await edit("https://example.com");
    await hint.find("button").trigger("click");
    await flushPromises();
    expect(backend.called("plugin:opener|open_url")[0].url).toBe("https://support.google.com/youtube/answer/13748639");
  });
});
