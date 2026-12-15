// Library preferences set in Settings (kept in this browser profile, like
// the library's sort).
const UNREAD_FIRST = 'screentone.libraryUnreadFirst';

/** Titles with unread chapters listed before caught-up ones. */
export function unreadFirst(): boolean {
  try {
    return localStorage.getItem(UNREAD_FIRST) === 'true';
  } catch {
    return false;
  }
}

export function setUnreadFirst(on: boolean) {
  try {
    localStorage.setItem(UNREAD_FIRST, String(on));
  } catch {}
}
