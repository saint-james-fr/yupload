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

const link = (name: string) => wrapper.findAll(".web-link").find((b) => b.text() === name);
const opened = () => backend.called("plugin:opener|open_url").map((args) => args.url);

async function follow(name: string) {
  await link(name)!.trigger("click");
  await flushPromises();
}

describe("main menu web links", () => {
  it("opens Discogs and the connected channel in the browser", async () => {
    await open({ get_youtube_channel_url: () => "https://www.youtube.com/channel/UCdemo" });
    expect(backend.called("get_youtube_channel_url")).toEqual([]);

    await follow("Discogs");
    await follow("My channel");

    expect(opened()).toEqual(["https://www.discogs.com/", "https://www.youtube.com/channel/UCdemo"]);
  });

  it("opens YouTube when the channel cannot be read", async () => {
    await open({
      get_youtube_channel_url: () => {
        throw "channels.list failed";
      },
    });

    await follow("My channel");

    expect(opened()).toEqual(["https://www.youtube.com/"]);
  });

  it("has no channel link without a YouTube connection", async () => {
    await open({ check_youtube_auth: () => false });

    expect(link("My channel")).toBeUndefined();
    expect(link("Discogs")).toBeDefined();
  });
});
