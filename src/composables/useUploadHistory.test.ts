import { afterEach, describe, expect, it } from "vitest";
import { fakeBackend } from "../test/tauri";
import { useUploadHistory } from "./useUploadHistory";

let backend: ReturnType<typeof fakeBackend>;
afterEach(() => backend.reset());

describe("useUploadHistory", () => {
  it("appends new entries after the stored ones", async () => {
    backend = fakeBackend({ get_upload_history: () => [{ id: "old" }] });
    await useUploadHistory().addMultiple([{ id: "new" } as any]);

    expect(backend.called("save_upload_history")[0].uploads.map((u: any) => u.id)).toEqual(["old", "new"]);
  });
});
