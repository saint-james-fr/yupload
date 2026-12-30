import { flushPromises, mount, type VueWrapper } from "@vue/test-utils";
import { afterEach, describe, expect, it } from "vitest";
import { fakeBackend } from "../test/tauri";
import MainMenu from "./MainMenu.vue";

let backend: ReturnType<typeof fakeBackend>;
let wrapper: VueWrapper<any>;
afterEach(() => {
  wrapper.unmount();
  backend.reset();
});

async function open(handlers: Parameters<typeof fakeBackend>[0] = {}) {
  backend = fakeBackend(handlers);
  wrapper = mount(MainMenu);
  await flushPromises();
}

const link = (label: string) => wrapper.find(`button.web-link[aria-label="${label}"]`);
const opened = () => backend.called("plugin:opener|open_url").map((args) => args.url);

async function follow(label: string) {
  await link(label).trigger("click");
  await flushPromises();
}

describe("main menu web links", () => {
  it("opens Discogs and the connected channel in the browser", async () => {
    await open({ get_youtube_channel_url: () => "https://www.youtube.com/channel/UCdemo" });
    expect(backend.called("get_youtube_channel_url")).toEqual([]);

    await follow("Open Discogs");
    await follow("Open my YouTube channel");

    expect(opened()).toEqual(["https://www.discogs.com/", "https://www.youtube.com/channel/UCdemo"]);
  });

  it("opens YouTube when the channel cannot be read", async () => {
    await open({
      get_youtube_channel_url: () => {
        throw "channels.list failed";
      },
    });

    await follow("Open my YouTube channel");

    expect(opened()).toEqual(["https://www.youtube.com/"]);
  });

  it("has no channel link without a YouTube connection", async () => {
    await open({ check_youtube_auth: () => false });

    expect(link("Open my YouTube channel").exists()).toBe(false);
    expect(link("Open Discogs").exists()).toBe(true);
  });
});
