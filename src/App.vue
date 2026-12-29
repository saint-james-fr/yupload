<script setup lang="ts">
import { computed, ref, onMounted, watch } from "vue";
import MainMenu from "./views/MainMenu.vue";
import VideoUpload from "./views/VideoUpload.vue";
import UnifiedUploadPage from "./views/UnifiedUploadPage.vue";
import Settings from "./views/Settings.vue";
import AudioNormalize from "./views/AudioNormalize.vue";
import UploadHistory from "./views/UploadHistory.vue";
import FAQ from "./views/FAQ.vue";
import PrivacyPolicy from "./views/PrivacyPolicy.vue";
import SuccessPage from "./views/SuccessPage.vue";
import type { SuccessContext } from "./views/SuccessPage.vue";
import { usePredefinedBackgrounds } from "./composables/usePredefinedBackgrounds";
import { usePreferences } from "./composables/usePreferences";
import { uploadJobs, type UploadView } from "./composables/useUploadJobs";

type View = "menu" | "creation" | "upload" | "unified-upload" | "settings" | "normalize" | "history" | "faq" | "privacy" | "success";

const currentView = ref<View>("menu");
const successContext = ref<SuccessContext | null>(null);

// Upload screens with a run stay alive; a finished one is dropped once it has been seen.
const VIEW_COMPONENTS: Record<UploadView, string> = {
  "unified-upload": "UnifiedUploadPage",
  upload: "VideoUpload",
};
const keptViews = computed(() => [...uploadJobs.keys()].map((view) => VIEW_COMPONENTS[view]));

watch(currentView, (view, previous) => {
  for (const [name, job] of uploadJobs) {
    // Leaving a finished screen drops it, and so does opening the other one: both
    // listen to the same upload events.
    const replaced = view in VIEW_COMPONENTS && view !== name;
    if (!job.running && (previous === name || replaced)) uploadJobs.delete(name);
  }
});

// A run that ends while the user is elsewhere must not pull them away.
const navigateFrom = (
  sender: UploadView,
  view: Parameters<typeof handleViewSelect>[0],
  payload?: SuccessContext,
) => {
  if (currentView.value !== sender) return;
  // The success page shows the result: nothing left to come back to.
  if (view === "success") uploadJobs.delete(sender);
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
    currentView.value = view === "success" ? "menu" : view;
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
  currentView.value = view;
};

// Preload predefined backgrounds at app launch
const { loadPreferences } = usePreferences();
const { loadPredefinedBackgrounds } = usePredefinedBackgrounds();
onMounted(async () => {
  // Load preferences first to ensure validation works correctly
  await loadPreferences();
  // Then load predefined backgrounds
  loadPredefinedBackgrounds();
});
</script>

<template>
  <KeepAlive :include="keptViews">
    <VideoUpload
      v-if="currentView === 'upload'"
      @back="handleBackToMenu"
      @navigate="(view, payload) => navigateFrom('upload', view, payload)"
    />
    <UnifiedUploadPage
      v-else-if="currentView === 'unified-upload'"
      @back="handleBackToMenu"
      @navigate="(view, payload) => navigateFrom('unified-upload', view, payload)"
    />
  </KeepAlive>
  <MainMenu v-if="currentView === 'menu'" @select="handleViewSelect" />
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
