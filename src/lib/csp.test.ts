/** The CSP must allow every URL form the app uses to show and read local files. */
import { readFileSync } from "node:fs";
import { convertFileSrc } from "@tauri-apps/api/core";
import { clearMocks, mockConvertFileSrc } from "@tauri-apps/api/mocks";
import { afterEach, describe, expect, it } from "vitest";

const csp: string = JSON.parse(readFileSync("src-tauri/tauri.conf.json", "utf8")).app.security.csp;
const directives = new Map(
  csp.split(";").map((d) => {
    const [name, ...sources] = d.trim().split(/\s+/);
    return [name, sources] as const;
  }),
);

const allows = (directive: string, url: string) => {
  const { protocol, host } = new URL(url);
  return directives.get(directive)!.some((source) => source === protocol || source === `${protocol}//${host}`);
};

afterEach(() => clearMocks());

describe("content security policy", () => {
  // Windows serves assets over http://asset.localhost, macOS and Linux over asset://.
  it.each(["windows", "macos"] as const)("lets %s show, play and read a local file", (os) => {
    mockConvertFileSrc(os);
    const url = convertFileSrc(os === "windows" ? "C:\\music\\cover.png" : "/music/cover.png");

    for (const directive of ["img-src", "media-src", "connect-src"]) {
      expect(allows(directive, url), `${directive} ${url}`).toBe(true);
    }
  });

  it("lets the crop editor draw the blob it builds", () => {
    expect(allows("img-src", "blob:http://tauri.localhost/1234")).toBe(true);
  });
});
