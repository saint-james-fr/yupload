import { describe, expect, it } from "vitest";
import { metadataProblem, phaseStatus, pipelineItems, tagsLength, toUploadRequest, type Progress } from "./uploads";

const video = (patch = {}) =>
  ({ title: "Demo", description: "", tags: [], privacyStatus: "private", publishAt: null, ...patch }) as any;

describe("what YouTube accepts", () => {
  it("counts tags the way YouTube does", () => {
    expect(tagsLength([])).toBe(0);
    // ab + "c d" in quotes + the separator
    expect(tagsLength(["ab", "c d"])).toBe(8);
  });

  it.each([
    [{}, null],
    [{ title: " " }, "no title"],
    [{ title: "é".repeat(101) }, "100 characters"],
    [{ title: "🎵".repeat(100) }, null],
    [{ description: "a <b>" }, "< or >"],
    [{ description: "x".repeat(5001) }, "5000 characters"],
    [{ tags: ["x".repeat(250), "y".repeat(250)] }, "500 characters of tags"],
    [{ publishAt: "2020-01-01T10:00" }, "past"],
    // Only a private video is scheduled.
    [{ publishAt: "2020-01-01T10:00", privacyStatus: "public" }, null],
  ])("%o", (patch, problem) => {
    const found = metadataProblem(video(patch));
    if (problem) expect(found).toContain(problem);
    else expect(found).toBeNull();
  });

  it("sends a draft as private, and a schedule only with a private video", () => {
    const at = "2999-01-01T10:00";
    const sent = (privacyStatus: string, force = false) =>
      toUploadRequest("/v.mp4", video({ privacyStatus, publishAt: at }), force);
    expect(sent("private").publish_at).toBe(new Date(at).toISOString());
    expect(sent("public")).toMatchObject({ privacy_status: "public", publish_at: undefined });
    expect(sent("draft")).toMatchObject({ privacy_status: "private", publish_at: undefined });
    expect(sent("public", true).privacy_status).toBe("private");
  });
});

describe("the state of a phase", () => {
  const item = (status: Progress["status"], message = "") => ({ status, message, progress: 0 });
  it.each([
    [[], "pending"],
    [[item("completed"), item("pending")], "active"],
    [[item("completed"), item("failed")], "done"],
    [[item("failed", "Cancelled"), item("failed", "Cancelled")], "cancelled"],
    [[item("failed", "Cancelled"), item("failed", "Refused")], "failed"],
  ])("%o is %s", (items, status) => expect(phaseStatus(items)).toBe(status));
});

describe("the rows of a phase", () => {
  const row = (progress: Partial<Progress>) =>
    pipelineItems(new Map([[0, { progress: 0, message: "", status: "failed", ...progress }]]), () => "", () => ({ name: "a" }))[0];

  it("says why a video failed once", () => {
    expect(row({ message: "Refused", error: "Refused" })).toMatchObject({ message: undefined, stepLabel: "Failed", error: "Refused" });
  });

  it("a cancelled video has no error", () => {
    expect(row({ message: "Cancelled", error: "Cancelled" })).toMatchObject({ stepLabel: "Cancelled", error: undefined });
  });
});
