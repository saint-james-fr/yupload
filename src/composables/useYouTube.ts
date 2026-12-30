import { ref } from "vue";
import { invoke } from "@tauri-apps/api/core";

export type YouTubePlaylist = { id: string; title: string };

export function useYouTube() {
  const isAuthenticated = ref(false);
  const isAuthenticating = ref(false);
  const error = ref<string | null>(null);
  const playlists = ref<YouTubePlaylist[]>([]);
  const isLoadingPlaylists = ref(false);
  
  const checkAuthStatus = async () => {
    try {
      const authenticated = await invoke<boolean>("check_youtube_auth");
      isAuthenticated.value = authenticated;
      // Clear error if we successfully checked status
      if (authenticated) {
        error.value = null;
      }
    } catch (err) {
      // Client not initialized or not authenticated
      isAuthenticated.value = false;
      // Don't set error here - this is expected when not authenticated
    }
  };

  /** Calling it again opens a new sign-in page: the backend drops the one before. */
  let attempt = 0;
  const authenticate = async () => {
    const mine = ++attempt;
    isAuthenticating.value = true;
    error.value = null;
    try {
      await invoke("authenticate_youtube");
      if (mine !== attempt) return;
      isAuthenticated.value = true;
      await loadPlaylists();
    } catch (err) {
      if (mine !== attempt) return;
      const message = String(err);
      error.value = message.includes("connection has expired") || message.includes("reconnect your YouTube account")
        ? "Your YouTube connection has expired. Please reconnect your YouTube account."
        : `Failed to authenticate: ${message}`;
      isAuthenticated.value = false;
    } finally {
      if (mine === attempt) isAuthenticating.value = false;
    }
  };

  const disconnect = async () => {
    try {
      isAuthenticating.value = true;
      error.value = null;
      await invoke("disconnect_youtube");
      isAuthenticated.value = false;
      playlists.value = [];
    } catch (err) {
      error.value = `Failed to disconnect: ${err}`;
    } finally {
      isAuthenticating.value = false;
    }
  };

  const loadPlaylists = async () => {
    if (!isAuthenticated.value) return;
    try {
      isLoadingPlaylists.value = true;
      error.value = null;
      const list = await invoke<YouTubePlaylist[]>("list_youtube_playlists");
      playlists.value = list ?? [];
    } catch (err) {
      const errorMsg = String(err);
      // Check if this is an authentication error that requires re-auth
      if (errorMsg.includes("connection has expired") || 
          errorMsg.includes("reconnect your YouTube account") ||
          errorMsg.includes("invalid_grant") ||
          errorMsg.includes("Token expired")) {
        isAuthenticated.value = false;
        error.value = "Your YouTube connection has expired. Please reconnect your YouTube account in Settings.";
      } else {
        error.value = `Failed to load playlists: ${errorMsg}`;
      }
      playlists.value = [];
    } finally {
      isLoadingPlaylists.value = false;
    }
  };

  return {
    isAuthenticated,
    isAuthenticating,
    error,
    playlists,
    isLoadingPlaylists,
    checkAuthStatus,
    authenticate,
    disconnect,
    loadPlaylists
  };
}
