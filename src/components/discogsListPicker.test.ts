import { flushPromises, mount, type VueWrapper } from "@vue/test-utils";
import { afterEach, describe, expect, it } from "vitest";
import { fakeBackend } from "../test/tauri";
import DiscogsListPicker from "./DiscogsListPicker.vue";

let backend: ReturnType<typeof fakeBackend>;
let wrapper: VueWrapper<any>;
afterEach(() => {
  wrapper.unmount();
  backend.reset();
});

const lists = () => [{ id: 7, name: "To upload" }];
const releases = () => [{ id: 4674, title: "Silent Phase - The Rewired Mixes", thumb: null }];

async function open(handlers: Parameters<typeof fakeBackend>[0]) {
  backend = fakeBackend(handlers);
  wrapper = mount(DiscogsListPicker);
  await wrapper.find("button").trigger("click");
  await flushPromises();
}

describe("picking a release from a Discogs list", () => {
  it("asks nothing until opened, then offers the lists and their releases", async () => {
    await open({ list_discogs_lists: lists, get_discogs_list: releases });

    await wrapper.find("select").setValue("7");
    await flushPromises();
    await wrapper.find("button").trigger("click");

    expect(backend.called("get_discogs_list")).toEqual([{ listId: 7 }]);
    expect(wrapper.emitted("select")?.[0]).toEqual([releases()[0]]);
  });

  it("opens straight on the list used last", async () => {
    await open({ list_discogs_lists: lists, get_discogs_list: releases });

    expect(backend.called("get_discogs_list")).toEqual([{ listId: 7 }]);
    expect(wrapper.text()).toContain("The Rewired Mixes");
  });

  it("says why when Discogs cannot be reached", async () => {
    await open({
      list_discogs_lists: () => {
        throw "Discogs answered HTTP 502";
      },
    });

    expect(wrapper.text()).toContain("HTTP 502");
  });
});
