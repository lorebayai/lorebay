"use client";

import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useRef,
  useState,
  useSyncExternalStore,
  type SetStateAction,
} from "react";

/** `{account ID}:{namespace ID}`; without it the page alone holds the words. */
export const KeptDraftOwner = createContext<string | undefined>(undefined);

const prefix = "lorebay:draft:";
// In localStorage, so a tab that missed a sign-out still drops what it held before.
const signOutMark = "lorebay:drafts-signed-out";

const never = () => () => {};

// The server draws no draft, so neither may the first render in the browser.
function useKeyPrefix() {
  const owner = useContext(KeptDraftOwner);
  const hydrated = useSyncExternalStore(
    never,
    () => true,
    () => false,
  );
  return owner && hydrated ? `${prefix}${owner}:` : undefined;
}

function readFields(key: string): Record<string, unknown> {
  try {
    const stored = JSON.parse(sessionStorage.getItem(key) ?? "null") as {
      since: string | null;
      fields: Record<string, unknown>;
    } | null;
    return stored?.since === localStorage.getItem(signOutMark)
      ? stored.fields
      : {};
  } catch {
    return {};
  }
}

function hasWords(value: unknown) {
  return typeof value === "object" && value !== null
    ? Object.values(value).some(Boolean)
    : Boolean(value);
}

function writeField(key: string, field: string, value: unknown): boolean {
  const fields = Object.fromEntries(
    Object.entries(readFields(key)).filter(([name]) => name !== field),
  );
  if (hasWords(value)) fields[field] = value;
  try {
    if (Object.keys(fields).length === 0) sessionStorage.removeItem(key);
    else
      sessionStorage.setItem(
        key,
        JSON.stringify({
          since: localStorage.getItem(signOutMark),
          fields,
        }),
      );
    return true;
  } catch {
    // Without storage the words last as long as the page.
    return false;
  }
}

function keysFrom(start: string) {
  try {
    return Object.keys(sessionStorage).filter((key) => key.startsWith(start));
  } catch {
    return [];
  }
}

function removeKeys(start: string) {
  try {
    for (const key of keysFrom(start)) sessionStorage.removeItem(key);
  } catch {
    // Nothing was kept where storage is refused.
  }
}

export function forgetKeptDrafts() {
  removeKeys(prefix);
}

/** Drops every tab's drafts, including a tab that never hears of the sign-out. */
export function endKeptDrafts() {
  try {
    localStorage.setItem(signOutMark, crypto.randomUUID());
  } catch {
    // This tab's own drafts still go below.
  }
  forgetKeptDrafts();
}

export function readKeptDraft(
  owner: string | undefined,
  requestId: string | undefined,
  field: string,
): unknown {
  if (!owner || !requestId) return undefined;
  return readFields(`${prefix}${owner}:${requestId}`)[field];
}

/**
 * State that survives a reload, kept by request. `restored` turns true once a stored value
 * replaces `initial`, for parts that read their value only when they mount. `saved` is true
 * only when the current value is stored in sessionStorage.
 */
export function useKeptDraft<T>(
  requestId: string | undefined,
  field: string,
  initial: T,
) {
  const start = useKeyPrefix();
  const key = start && requestId ? `${start}${requestId}` : undefined;
  const [held, setHeld] = useState<{
    requestId?: string;
    key?: string;
    value: T;
    restored: boolean;
    saved: boolean;
  }>({ requestId, value: initial, restored: false, saved: false });
  if (requestId !== held.requestId || key !== held.key) {
    const stored = key ? (readFields(key)[field] as T | undefined) : undefined;
    setHeld({
      requestId,
      key,
      // Words held for one request must not move to another.
      value: stored ?? (requestId === held.requestId ? held.value : initial),
      restored: stored !== undefined,
      saved: stored !== undefined,
    });
  }
  useEffect(() => {
    if (held.key) writeField(held.key, field, held.value);
  }, [field, held]);
  const set = useCallback(
    (next: SetStateAction<T>) => {
      // A form that closes on the same press never runs the effect above.
      const written =
        held.key && typeof next !== "function"
          ? writeField(held.key, field, next) && hasWords(next)
          : undefined;
      setHeld((current) => ({
        ...current,
        value:
          typeof next === "function"
            ? (next as (value: T) => T)(current.value)
            : next,
        ...(written !== undefined ? { saved: written } : {}),
      }));
    },
    [field, held.key],
  );
  return [held.value, set, held.restored, held.saved] as const;
}

/** Removes one request's kept words, once a send from outside their form succeeds. */
export function useForgetKeptDraft() {
  const start = useKeyPrefix();
  return useCallback(
    (requestId: string) => {
      // This key alone: version 1 of a result begins the key of version 10.
      try {
        if (start) sessionStorage.removeItem(`${start}${requestId}`);
      } catch {
        // Nothing was kept where storage is refused.
      }
    },
    [start],
  );
}

/** A closed request's words stay on screen until the reader leaves it. */
export function useForgetOnLeave(closed: readonly string[]) {
  const forget = useForgetKeptDraft();
  const latest = useRef(closed);
  useEffect(() => {
    latest.current = closed;
  });
  // Only unmounting is leaving: the list also changes while its words are still on screen.
  useEffect(
    () => () => {
      latest.current.forEach(forget);
    },
    [forget],
  );
}

/**
 * Keeps a page's map of unsent words, each entry under its request, across a reload. `shown`
 * brings back one request's entry and null brings back all; returns the restored requests.
 */
export function useKeptEntries<Entry extends { requestId: string }>(
  field: string,
  entries: Readonly<Record<string, Entry>>,
  setEntries: (
    restore: (
      current: Readonly<Record<string, Entry>>,
    ) => Record<string, Entry>,
  ) => void,
  shown: string | null | undefined,
) {
  const start = useKeyPrefix();
  const [read, setRead] = useState<{
    field: string;
    shown: ReadonlySet<string | null>;
    restored: ReadonlySet<string>;
  }>({ field, shown: new Set(), restored: new Set() });
  if (
    start &&
    shown !== undefined &&
    (read.field !== field || !read.shown.has(shown))
  ) {
    const stored = Object.fromEntries(
      (shown === null ? keysFrom(start) : [`${start}${shown}`]).flatMap((key) =>
        Object.entries((readFields(key)[field] ?? {}) as Record<string, Entry>),
      ),
    );
    const before = read.field === field ? read : undefined;
    setRead({
      field,
      shown: new Set(before?.shown).add(shown),
      restored: new Set([
        ...(before?.restored ?? []),
        ...Object.values(stored).map(({ requestId }) => requestId),
      ]),
    });
    if (Object.keys(stored).length > 0)
      setEntries((current) => ({ ...stored, ...current }));
  }
  const written = useRef({ field, entries });
  useEffect(() => {
    // A new field is another page's map; the words under the old one stay kept.
    const before =
      written.current.field === field
        ? Object.values(written.current.entries)
        : [];
    written.current = { field, entries };
    if (!start) return;
    const ids = [...before, ...Object.values(entries)].map(
      ({ requestId }) => requestId,
    );
    for (const id of new Set(ids))
      writeField(
        `${start}${id}`,
        field,
        Object.fromEntries(
          Object.entries(entries).filter(([, entry]) => entry.requestId === id),
        ),
      );
  }, [entries, field, start]);
  return read.restored;
}
