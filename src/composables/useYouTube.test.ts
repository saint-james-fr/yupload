import { describe, it, expect, afterEach } from "vitest";
import { mockIPC, clearMocks } from "@tauri-apps/api/mocks";
import { useYouTube } from "./useYouTube";

afterEach(() => clearMocks());

describe("signing in again while a sign-in is still waiting", () => {
  it("reports only the last attempt", async () => {
    const waiting: Array<{ resolve: () => void; reject: (reason: string) => void }> = [];
    mockIPC((cmd) =>
      cmd === "authenticate_youtube"
        ? new Promise<void>((resolve, reject) => waiting.push({ resolve, reject }))
        : [],
    );
    const youtube = useYouTube();

    const first = youtube.authenticate();
    const second = youtube.authenticate();
    waiting[0].reject("Failed to receive authorization code");
    await first;

    expect(youtube.error.value).toBeNull();
    expect(youtube.isAuthenticating.value).toBe(true);

    waiting[1].resolve();
    await second;
    expect(youtube.isAuthenticated.value).toBe(true);
    expect(youtube.isAuthenticating.value).toBe(false);
  });
});
