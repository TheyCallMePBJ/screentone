// Library preferences set in Settings (kept in this browser profile, like
// the library's sort).
const UNREAD_FIRST = 'screentone.libraryUnreadFirst';
const MAIN_SOURCE_SORT = 'screentone.librarySortMainOnly';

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

/** A series read from several sources sorts by Latest update using its
 *  main source's chapters only (off: the newest chapter of any source). */
export function sortByMainSource(): boolean {
  try {
    return localStorage.getItem(MAIN_SOURCE_SORT) === 'true';
  } catch {
    return false;
  }
}

export function setSortByMainSource(on: boolean) {
  try {
    localStorage.setItem(MAIN_SOURCE_SORT, String(on));
  } catch {}
}
