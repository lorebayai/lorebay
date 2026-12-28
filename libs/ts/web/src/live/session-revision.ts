export const sessionRevisionCookie = "__Host-lorebay-browser-revision";
export const sessionRevisionStorage = "lorebay:session-revision";

let shared: string | undefined;

/** A marker for cookie replacement. The browser never uses it to authenticate. */
export function sessionRevision() {
  const prefix = `${sessionRevisionCookie}=`;
  return document.cookie
    .split(/;\s*/u)
    .find((part) => part.startsWith(prefix))
    ?.slice(prefix.length);
}

/** Wakes the other tabs when an action or a new document sees replaced cookies. */
export function shareSessionRevision() {
  const revision = sessionRevision();
  if (!revision || revision === shared) return;
  shared = revision;
  try {
    if (localStorage.getItem(sessionRevisionStorage) !== revision)
      localStorage.setItem(sessionRevisionStorage, revision);
  } catch {
    // Running checks still read the cookie when storage is disabled.
  }
}
