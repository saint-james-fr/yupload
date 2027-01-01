/**
 * Upload screens that outlive a visit: the running one, the batches waiting behind it, and
 * finished ones until they have been seen. One run at a time, because every run shares the
 * backend's events and cancellation tokens.
 */
import { computed, reactive, watch } from "vue";

export type UploadView = "unified-upload" | "upload";

export interface UploadSession {
  id: number;
  view: UploadView;
  state: "draft" | "queued" | "running" | "done";
  label: string;
  /** Opened while another run was going: kept when left, until it has run. */
  next: boolean;
  /** Has files, so it is worth keeping and listing. */
  filled: boolean;
  /** Its result has been shown: dropped as soon as it has finished tidying up. */
  seen: boolean;
  /** Queue order. */
  queuedAt: number;
  /** Why a queued batch did not start. */
  notice: string;
  /** Prepared by an agent. */
  agent?: boolean;
  /** An agent asked to publish it, and the user has not answered. */
  approval?: boolean;
  /** Queued by an agent alone: the publishing setting is checked again when its turn comes. */
  unattended?: boolean;
}

export const sessions = reactive<UploadSession[]>([]);
let lastId = 0;

export const hasRunningUpload = () => sessions.some((s) => s.state === "running");

export function addSession(view: UploadView, next: boolean): UploadSession {
  sessions.push({ id: ++lastId, view, state: "draft", label: "", next, filled: false, seen: false, queuedAt: 0, notice: "" });
  return sessions[sessions.length - 1];
}

export function removeSession(session: UploadSession) {
  const index = sessions.indexOf(session);
  if (index !== -1) sessions.splice(index, 1);
}

/** Back to the user: whatever was asked for is forgotten. */
export const toDraft = (session: UploadSession) =>
  Object.assign(session, { state: "draft", approval: false, unattended: false });

export function queueSession(session: UploadSession) {
  session.state = "queued";
  session.approval = false;
  session.queuedAt = ++lastId;
  session.notice = "";
}

export const nextQueued = () =>
  sessions.filter((s) => s.state === "queued").sort((a, b) => a.queuedAt - b.queuedAt)[0];

/** Reports a screen's run to its session. */
export function useUploadSession(
  id: () => number | undefined,
  screen: { running: () => boolean; filled: () => boolean; label: () => string },
) {
  const session = () => sessions.find((s) => s.id === id());

  watch(screen.running, (running) => {
    const s = session();
    if (!s) return;
    if (running) Object.assign(s, { state: "running", next: false, approval: false, notice: "", label: screen.label() });
    else if (s.state === "running") {
      s.state = "done";
      if (s.seen) removeSession(s);
    }
  });
  watch(screen.label, (label) => {
    const s = session();
    if (s) s.label = label;
  });
  watch(screen.filled, (filled) => {
    const s = session();
    if (s) s.filled = filled;
  });

  /** True when starting now would collide with another screen's run. */
  return { mustWait: computed(() => sessions.some((s) => s.state === "running" && s.id !== id())) };
}

/** "Upload to YouTube 2 / 5", from the phase a pipeline is working on. */
export const phaseLabel = (
  phases: Array<{ label: string; status: string; completed?: number; total?: number }>,
) => {
  const phase = phases.find((p) => p.status === "active");
  if (!phase) return "Upload in progress";
  return phase.total ? `${phase.label} ${phase.completed ?? 0} / ${phase.total}` : phase.label;
};
