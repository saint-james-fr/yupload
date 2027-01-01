import { ref } from "vue";
import { isPermissionGranted, requestPermission, sendNotification } from "@tauri-apps/plugin-notification";

export const useNotifications = () => {
  const permissionState = ref<"unknown" | "granted" | "denied">("unknown");

  const update = async (ask: () => Promise<boolean>): Promise<boolean> => {
    try {
      const granted = await ask();
      permissionState.value = granted ? "granted" : "denied";
      return granted;
    } catch (err) {
      console.error("Failed to read the notification permission:", err);
      permissionState.value = "unknown";
      return false;
    }
  };

  const initializePermission = () => update(isPermissionGranted);
  const requestPermissionExplicit = () => update(async () => (await requestPermission()) === "granted");

  /** Asks for the permission first when it is missing. */
  const notify = async (title: string, body: string): Promise<boolean> => {
    if (!(await initializePermission()) && !(await requestPermissionExplicit())) return false;
    try {
      sendNotification({ title, body });
      return true;
    } catch (err) {
      console.error("Failed to send notification:", err);
      return false;
    }
  };

  return { permissionState, initializePermission, requestPermissionExplicit, notify };
};
