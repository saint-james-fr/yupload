<script setup lang="ts">
import { computed, nextTick, ref, onMounted, watch } from "vue";
import MainMenu from "./views/MainMenu.vue";
import VideoUpload from "./views/VideoUpload.vue";
import UnifiedUploadPage from "./views/UnifiedUploadPage.vue";
import Settings from "./views/Settings.vue";
import AudioNormalize from "./views/AudioNormalize.vue";
import UploadHistory from "./views/UploadHistory.vue";
import FAQ from "./views/FAQ.vue";
import PrivacyPolicy from "./views/PrivacyPolicy.vue";
import SuccessPage from "./views/SuccessPage.vue";
import Button from "./components/ui/Button.vue";
import { mcpStatus, refusedAlone, useMcpBridge } from "./composables/useMcpBridge";
import type { BatchController } from "./lib/mcp/batch";
import { Clock } from "lucide-vue-next";
import type { SuccessContext } from "./views/SuccessPage.vue";
import { usePredefinedBackgrounds } from "./composables/usePredefinedBackgrounds";
import {
  addSession,
  hasRunningUpload,
  nextQueued,
  queueSession,
  removeSession,
  sessions,
  toDraft,
  type UploadSession,
  type UploadView,
} from "./composables/useUploadJobs";

type View = "menu" | "creation" | "upload" | "unified-upload" | "settings" | "normalize" | "history" | "faq" | "privacy" | "success";

const currentView = ref<View>("menu");
const successContext = ref<SuccessContext | null>(null);

// One screen per upload session, hidden rather than destroyed while the user is elsewhere.
const SCREENS = { "unified-upload": UnifiedUploadPage, upload: VideoUpload };
const activeId = ref<number | null>(null);
const shownId = computed(() => (currentView.value in SCREENS ? activeId.value : null));
type Screen = { start: () => Promise<void>; batch: BatchController };
const screens = new Map<number, Screen>();
const setScreen = (id: number, screen: unknown) => {
  if (screen) screens.set(id, screen as Screen);
  else screens.delete(id);
};

useMcpBridge(screens);

const approve = (session: UploadSession) => {
  session.approval = false;
  void screens.get(session.id)?.start();
};

const openSession = (session: UploadSession) => {
  activeId.value = session.id;
  currentView.value = session.view;
};

/** The next batch of this kind, else its finished run, else a new screen. */
const openUpload = (view: UploadView) => {
  const busy = hasRunningUpload();
  const mine = sessions.filter((s) => s.view === view && !s.seen);
  openSession(mine.find((s) => s.next) ?? (busy ? undefined : mine[0]) ?? addSession(view, busy));
};

watch(shownId, (_, previous) => {
  // Hidden screens stay in the page: their previews must not go on playing.
  document.querySelectorAll<HTMLMediaElement>("audio, video").forEach((media) => media.pause());
  const left = sessions.find((s) => s.id === previous);
  if (left && (left.state === "done" || (left.state === "draft" && !(left.next && left.filled)))) {
    removeSession(left);
  }
});

const startNext = async () => {
  const session = nextQueued();
  const screen = session && screens.get(session.id);
  if (!session || !screen) return;
  if (session.unattended) {
    // The user may have changed what agents can do while it was waiting.
    const { enabled, publishing } = await mcpStatus();
    if (session.state !== "queued") return startNext();
    if (!enabled || publishing === "ask" || refusedAlone(publishing, screen.batch.read())) {
      toDraft(session).approval = true;
      return startNext();
    }
  }
  toDraft(session);
  void screen.start();
  await nextTick();
  if (!hasRunningUpload()) {
    // Signed out, output folder gone...: the screen says what is missing.
    session.notice = "It could not start. Check it, then start it again.";
    await startNext();
  }
};

watch(hasRunningUpload, (running) => {
  if (!running) void startNext();
});

// A run that ends while the user is elsewhere must not pull them away.
const navigateFrom = (
  session: UploadSession,
  view: Parameters<typeof handleViewSelect>[0],
  payload?: SuccessContext,
) => {
  if (shownId.value !== session.id) return;
  // The success page shows the result: nothing left to come back to.
  if (view === "success") session.seen = true;
  handleViewSelect(view, payload);
};

const handleViewSelect = (
  view: "upload" | "unified-upload" | "settings" | "normalize" | "history" | "faq" | "privacy" | "success",
  payload?: SuccessContext
) => {
  if (view === "success" && payload) {
    successContext.value = payload;
    currentView.value = "success";
  } else {
    successContext.value = null;
    if (view === "upload" || view === "unified-upload") openUpload(view);
    else currentView.value = view === "success" ? "menu" : view;
  }
};

const handleBackToMenu = () => {
  currentView.value = "menu";
  successContext.value = null;
};

const handleSuccessNavigate = (
  view: "menu" | "upload" | "unified-upload" | "normalize" | "history"
) => {
  successContext.value = null;
  if (view === "upload" || view === "unified-upload") openUpload(view);
  else currentView.value = view;
};

// Ready before the first track needs its preview.
onMounted(usePredefinedBackgrounds().loadBackgrounds);
</script>

<template>
  <div v-for="session in sessions" :key="session.id" v-show="shownId === session.id">
    <div v-if="session.state === 'queued' || session.notice" class="queue-banner" role="status">
      <template v-if="session.state === 'queued'">
        <Clock class="h-4 w-4 shrink-0" />
        <span>Waiting for the current upload, then it starts by itself.</span>
        <Button variant="outline" size="sm" @click="toDraft(session)">Edit</Button>
        <Button variant="ghost" size="sm" @click="handleBackToMenu">Back to Menu</Button>
      </template>
      <span v-else>{{ session.notice }}</span>
    </div>
    <div v-if="session.approval" class="queue-banner" role="alert">
      <span>An agent asks to publish this batch. Check it first.</span>
      <Button size="sm" @click="approve(session)">Publish</Button>
      <Button variant="ghost" size="sm" @click="session.approval = false">Decline</Button>
    </div>
    <div :inert="session.state === 'queued' || undefined">
      <component
        :is="SCREENS[session.view]"
        :ref="(screen: unknown) => setScreen(session.id, screen)"
        :session-id="session.id"
        @back="handleBackToMenu"
        @queue="queueSession(session)"
        @navigate="(view: any, payload: any) => navigateFrom(session, view, payload)"
      />
    </div>
  </div>
  <MainMenu v-if="currentView === 'menu'" @select="handleViewSelect" @open="openSession" />
  <Settings v-else-if="currentView === 'settings'" @back="handleBackToMenu" />
  <AudioNormalize
    v-else-if="currentView === 'normalize'"
    @back="handleBackToMenu"
    @navigate="handleViewSelect"
  />
  <UploadHistory v-else-if="currentView === 'history'" @back="handleBackToMenu" />
  <FAQ v-else-if="currentView === 'faq'" @back="handleBackToMenu" />
  <PrivacyPolicy v-else-if="currentView === 'privacy'" @back="handleBackToMenu" />
  <SuccessPage
    v-else-if="currentView === 'success' && successContext"
    :title="successContext.title"
    :summary="successContext.summary"
    :from="successContext.from"
    @navigate="handleSuccessNavigate"
  />
</template>

<style scoped>
/* A queued batch is locked: it must look it. */
[inert] {
  opacity: 0.6;
}
.queue-banner {
  position: sticky;
  top: 0;
  z-index: 30;
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 0.75rem;
  padding: 0.75rem 1rem;
  border-bottom: 1px solid var(--color-border);
  background: var(--color-card);
  color: var(--color-card-foreground);
  font-size: 0.875rem;
}
</style>
