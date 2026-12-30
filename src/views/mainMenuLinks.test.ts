import { flushPromises, mount, type VueWrapper } from "@vue/test-utils";
import { afterEach, describe, expect, it } from "vitest";
import { deferred, fakeBackend } from "../test/tauri";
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

const card = (name: string) => wrapper.find(`[aria-label="${name} account"]`);
const button = (label: string) => wrapper.findAll("[role=group] button").find((b) => (b.attributes("aria-label") ?? b.text()) === label);
const opened = () => backend.called("plugin:opener|open_url").map((args) => args.url);

async function follow(label: string) {
  await button(label)!.trigger("click");
  await flushPromises();
}

describe("main menu accounts", () => {
  it("opens Discogs and the connected channel in the browser", async () => {
    await open({ get_youtube_channel_url: () => "https://www.youtube.com/channel/UCdemo" });
    expect(backend.called("get_youtube_channel_url")).toEqual([]);

    await follow("Open Discogs");
    await follow("Open my channel");

    expect(opened()).toEqual(["https://www.discogs.com/", "https://www.youtube.com/channel/UCdemo"]);
  });

  it("opens YouTube when the channel cannot be read", async () => {
    await open({
      get_youtube_channel_url: () => {
        throw "channels.list failed";
      },
    });

    await follow("Open my channel");

    expect(opened()).toEqual(["https://www.youtube.com/"]);
  });

  it("says in words which account is connected and only offers to connect the other", async () => {
    await open({ check_youtube_auth: () => false, check_discogs_auth: () => true });

    expect(card("YouTube").text()).toContain("Not connected");
    expect(button("Connect YouTube")).toBeDefined();
    expect(button("Open my channel")).toBeUndefined();

    expect(card("Discogs").text()).toContain("Connected");
    expect(button("Connect Discogs")).toBeUndefined();
    expect(button("Open Discogs")).toBeDefined();
  });

  it("connects an account from its card", async () => {
    const signIn = deferred<null>();
    let connected = false;
    await open({ authenticate_discogs: () => signIn.promise, check_discogs_auth: () => connected });

    await button("Connect Discogs")!.trigger("click");
    expect(card("Discogs").text()).toContain("Connecting…");

    connected = true;
    signIn.resolve(null);
    await flushPromises();
    expect(card("Discogs").text()).toContain("Connected");
    expect(button("Connect Discogs")).toBeUndefined();
  });
});
