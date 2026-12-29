import { ref } from "vue";
import type { DiscogsRelease } from "../types";

export const useSharedModals = () => {
  // YouTube connection modal
  const showYouTubeConnectModal = ref(false);
  
  // Discogs release linking modal
  const showLinkToOtherVideosModal = ref(false);
  const pendingRelease = ref<DiscogsRelease | null>(null);
  const selectedItemsForLinking = ref<Set<number>>(new Set());
  
  // YouTube connection
  const showYouTubeConnection = () => {
    showYouTubeConnectModal.value = true;
  };
  
  const hideYouTubeConnection = () => {
    showYouTubeConnectModal.value = false;
  };
  
  // Discogs release linking
  const showReleaseLinker = (release: DiscogsRelease, totalItems: number) => {
    if (totalItems <= 1) return; // No point showing modal for single item
    
    pendingRelease.value = release;
    selectedItemsForLinking.value = new Set();
    showLinkToOtherVideosModal.value = true;
  };
  
  const toggleItemForLinking = (index: number, currentIndex: number | null) => {
    if (index === currentIndex) return; // Can't select current item
    
    if (selectedItemsForLinking.value.has(index)) {
      selectedItemsForLinking.value.delete(index);
    } else {
      selectedItemsForLinking.value.add(index);
    }
  };
  
  const applyReleaseToSelectedItems = (
    onApply: (release: DiscogsRelease, selectedIndices: number[]) => void
  ) => {
    if (!pendingRelease.value) return;
    
    const selectedIndices = Array.from(selectedItemsForLinking.value);
    onApply(pendingRelease.value, selectedIndices);
    
    // Close modal
    showLinkToOtherVideosModal.value = false;
    pendingRelease.value = null;
    selectedItemsForLinking.value = new Set();
  };
  
  const cancelReleaseLinker = () => {
    showLinkToOtherVideosModal.value = false;
    pendingRelease.value = null;
    selectedItemsForLinking.value = new Set();
  };
  
  return {
    // YouTube connection
    showYouTubeConnectModal,
    showYouTubeConnection,
    hideYouTubeConnection,
    
    // Discogs release linking
    showLinkToOtherVideosModal,
    pendingRelease,
    selectedItemsForLinking,
    showReleaseLinker,
    toggleItemForLinking,
    applyReleaseToSelectedItems,
    cancelReleaseLinker,
  };
};