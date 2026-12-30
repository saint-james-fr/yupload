import { ref } from "vue";
import { invoke } from "@tauri-apps/api/core";
import type { DiscogsSearchResult, DiscogsRelease } from "../types";

export function useDiscogs() {
  const isAuthenticated = ref(false);
  const isAuthenticating = ref(false);
  const error = ref<string | null>(null);
  const searchQuery = ref("");
  const searchResults = ref<DiscogsSearchResult[]>([]);
  const isSearching = ref(false);
  const selectedRelease = ref<DiscogsRelease | null>(null);
  const isLoadingRelease = ref(false);
  
  const checkAuthStatus = async () => {
    try {
      const authenticated = await invoke<boolean>("check_discogs_auth");
      isAuthenticated.value = authenticated;
    } catch (err) {
      // Client not initialized or not authenticated
      isAuthenticated.value = false;
    }
  };

  /** Calling it again opens a new sign-in page: the backend drops the one before. */
  let attempt = 0;
  const authenticate = async () => {
    const mine = ++attempt;
    isAuthenticating.value = true;
    error.value = null;
    try {
      await invoke("authenticate_discogs");
      if (mine !== attempt) return;
      isAuthenticated.value = true;
    } catch (err) {
      if (mine !== attempt) return;
      error.value = `Failed to authenticate: ${err}`;
      isAuthenticated.value = false;
    } finally {
      if (mine === attempt) isAuthenticating.value = false;
    }
  };

  const disconnect = async () => {
    try {
      isAuthenticating.value = true;
      error.value = null;
      await invoke("disconnect_discogs");
      isAuthenticated.value = false;
      searchQuery.value = "";
      searchResults.value = [];
      selectedRelease.value = null;
    } catch (err) {
      error.value = `Failed to disconnect: ${err}`;
    } finally {
      isAuthenticating.value = false;
    }
  };

  const search = async (query: string) => {
    if (!query.trim() || !isAuthenticated.value) return;
    
    try {
      isSearching.value = true;
      error.value = null;
      const response = await invoke<{ results: DiscogsSearchResult[] }>("search_discogs_releases", {
        query: query.trim()
      });
      searchResults.value = response.results;
    } catch (err) {
      error.value = `Search failed: ${err}`;
      searchResults.value = [];
    } finally {
      isSearching.value = false;
    }
  };

  const selectRelease = async (result: DiscogsSearchResult) => {
    if (!isAuthenticated.value) return;
    
    try {
      isLoadingRelease.value = true;
      error.value = null;
      
      // Get full release data
      const release = await invoke<DiscogsRelease>("get_discogs_release", {
        releaseId: result.id
      });
      
      selectedRelease.value = release;
      searchResults.value = [];
      searchQuery.value = "";
      
      return release;
    } catch (err) {
      error.value = `Failed to load release: ${err}`;
      selectedRelease.value = null;
      return null;
    } finally {
      isLoadingRelease.value = false;
    }
  };

  const clearSearch = () => {
    searchQuery.value = "";
    searchResults.value = [];
  };

  return {
    isAuthenticated,
    isAuthenticating,
    error,
    searchQuery,
    searchResults,
    isSearching,
    selectedRelease,
    isLoadingRelease,
    checkAuthStatus,
    authenticate,
    disconnect,
    search,
    selectRelease,
    clearSearch
  };
}
