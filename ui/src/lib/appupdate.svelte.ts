// Updates to the app itself: checked a little after startup (release builds,
// unless turned off in Settings) and on demand from Settings → About.

import { api, errorMessage, onAppUpdateProgress, type AppUpdate } from './api';
import { logError } from './notices.svelte';

const AUTO_KEY = 'screentone.checkAppUpdates';

export const appUpdate = $state({
  checking: false,
  /** The update found, if any. */
  available: null as AppUpdate | null,
  /** Set once a check finished (so "up to date" can be said). */
  checked: false,
  error: null as string | null,
  installing: false,
  /** Download progress, 0–1, or null when the size isn't known. */
  progress: null as number | null,
  /** The banner was closed this session. */
  dismissed: false,
});

/** Whether to check at startup (default on). */
export function autoCheck(): boolean {
  try {
    return localStorage.getItem(AUTO_KEY) !== 'off';
  } catch {
    return true;
  }
}

export function setAutoCheck(on: boolean) {
  try {
    localStorage.setItem(AUTO_KEY, on ? 'on' : 'off');
  } catch {}
}

export async function checkForAppUpdate() {
  appUpdate.checking = true;
  appUpdate.error = null;
  try {
    appUpdate.available = await api.checkAppUpdate();
    appUpdate.checked = true;
  } catch (e) {
    appUpdate.error = errorMessage(e);
  } finally {
    appUpdate.checking = false;
  }
}

export async function installAppUpdate() {
  appUpdate.installing = true;
  appUpdate.error = null;
  appUpdate.progress = null;
  const unlisten = await onAppUpdateProgress((done, total) => {
    appUpdate.progress = total ? done / total : null;
  });
  try {
    // Restarts into the new version when it works.
    await api.installAppUpdate();
  } catch (e) {
    appUpdate.error = errorMessage(e);
    logError('installing app update', e);
  } finally {
    unlisten();
    appUpdate.installing = false;
  }
}

/** The startup check: quietly (a failure only goes in the log). */
export function scheduleAppUpdateCheck() {
  if (!import.meta.env.PROD || !autoCheck()) return;
  setTimeout(async () => {
    await checkForAppUpdate();
    if (appUpdate.error) {
      logError('checking for app updates', appUpdate.error);
      appUpdate.error = null;
    }
  }, 10_000);
}
