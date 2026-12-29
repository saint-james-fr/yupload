/**
 * Upload runs that outlive their screen. A screen listed here stays alive while the
 * user is elsewhere (see App.vue), so its run, progress and results are kept.
 */
import { onUnmounted, reactive, watch } from "vue";

export type UploadView = "unified-upload" | "upload";

export const uploadJobs = reactive(new Map<UploadView, { running: boolean; label: string }>());

/** True while something is being encoded or uploaded. */
export const hasRunningUpload = () => [...uploadJobs.values()].some((job) => job.running);

export function useUploadJob(view: UploadView, running: () => boolean, label: () => string) {
  watch([running, label], ([isRunning, text]) => {
    const job = uploadJobs.get(view);
    if (isRunning) uploadJobs.set(view, { running: true, label: text });
    else if (job?.running) uploadJobs.set(view, { running: false, label: "Upload finished" });
  });
  onUnmounted(() => uploadJobs.delete(view));
}

/** "Upload to YouTube 2 / 5", from the phase a pipeline is working on. */
export const phaseLabel = (
  phases: Array<{ label: string; status: string; completed?: number; total?: number }>,
) => {
  const phase = phases.find((p) => p.status === "active");
  if (!phase) return "Upload in progress";
  return phase.total ? `${phase.label} ${phase.completed ?? 0} / ${phase.total}` : phase.label;
};
