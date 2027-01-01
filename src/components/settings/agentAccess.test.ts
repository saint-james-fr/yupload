import { flushPromises, mount, type VueWrapper } from "@vue/test-utils";
import { afterEach, describe, expect, it } from "vitest";
import { fakeBackend } from "../../test/tauri";
import AgentAccessSettings from "./AgentAccessSettings.vue";

let backend: ReturnType<typeof fakeBackend>;
let wrapper: VueWrapper<any>;
afterEach(() => {
  wrapper.unmount();
  backend.reset();
});

const status = (enabled: boolean) => ({
  enabled,
  running: enabled,
  url: "http://127.0.0.1:47811/mcp",
  token: enabled ? "demo-token" : null,
  publishing: "ask",
  error: null,
});

describe("agent access", () => {
  it("is off until enabled, then shows the command to connect an agent", async () => {
    backend = fakeBackend({
      get_mcp_status: () => status(false),
      set_mcp_enabled: ({ enabled }) => status(enabled),
    });
    wrapper = mount(AgentAccessSettings);
    await flushPromises();
    expect(wrapper.find('[data-testid="mcp-command"]').exists()).toBe(false);

    await wrapper.find('[role="switch"]').trigger("click");
    await flushPromises();

    expect(backend.called("set_mcp_enabled")).toEqual([{ enabled: true }]);
    expect(wrapper.find('[data-testid="mcp-command"]').text()).toContain("Bearer demo-token");
  });

  it("still offers a new token when the saved one cannot be read", async () => {
    backend = fakeBackend({
      get_mcp_status: () => ({ ...status(true), running: false, token: null, error: "The keychain refused" }),
      reset_mcp_token: () => status(true),
    });
    wrapper = mount(AgentAccessSettings);
    await flushPromises();
    expect(wrapper.find('[data-testid="mcp-command"]').exists()).toBe(false);

    await wrapper.findAll("button").find((b) => b.text() === "New token")!.trigger("click");
    await flushPromises();

    expect(wrapper.find('[data-testid="mcp-command"]').text()).toContain("Bearer demo-token");
  });
});
