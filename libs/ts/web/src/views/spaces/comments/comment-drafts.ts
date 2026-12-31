import type { CommentComposerDraft } from "@lorebay/ui/comment-composer";
import { useCallback, useSyncExternalStore } from "react";

const emptyDraft: CommentComposerDraft = { text: "", mentions: [] };
const drafts = new Map<string, CommentComposerDraft>();
const memoryDrafts = new Map<string, CommentComposerDraft>();
const changes = new EventTarget();
const posts = new Map<string, Map<CommentComposerDraft, Promise<void>>>();

function readDraft(key: string, persist: boolean): CommentComposerDraft {
  const store = persist ? drafts : memoryDrafts;
  const current = store.get(key);
  if (current) return current;
  if (!persist) return emptyDraft;

  try {
    const stored = window.localStorage.getItem(key);
    if (stored) {
      const values = new URLSearchParams(stored);
      const text = values.get("text") ?? "";
      const mentions = values.getAll("mention").flatMap((value) => {
        const match = /^(\d+),(\d+),(.*)$/su.exec(value);
        if (!match) return [];
        const start = Number(match[1]);
        const end = Number(match[2]);
        return end > start && end <= text.length
          ? [{ id: match[3] || null, start, end }]
          : [];
      });
      const draft = { text, mentions };
      store.set(key, draft);
      return draft;
    }
  } catch {
    return emptyDraft;
  }
  return emptyDraft;
}

function saveDraft(key: string, draft: CommentComposerDraft, persist: boolean) {
  const store = persist ? drafts : memoryDrafts;
  store.set(key, draft);
  if (persist) {
    try {
      if (draft.text) {
        const values = new URLSearchParams({ text: draft.text });
        for (const { start, end, id } of draft.mentions) {
          values.append(
            "mention",
            `${String(start)},${String(end)},${id ?? ""}`,
          );
        }
        window.localStorage.setItem(key, values.toString());
      } else window.localStorage.removeItem(key);
    } catch {
      // Storage can be unavailable inside an embedded workspace.
    }
  }
  changes.dispatchEvent(new Event(key));
}

export function useCommentDraft(
  namespace: string,
  record: string,
  viewer: string,
  reply?: string,
) {
  const hasViewer = viewer.length > 0;
  const key = [
    "lorebay.comment-draft",
    viewer,
    namespace,
    record,
    ...(reply ? ["reply", reply] : ["root"]),
  ]
    .map(encodeURIComponent)
    .join(":");
  const subscribe = useCallback(
    (listener: () => void) => {
      changes.addEventListener(key, listener);
      return () => {
        changes.removeEventListener(key, listener);
      };
    },
    [key],
  );
  const snapshot = useCallback(
    () => readDraft(key, hasViewer),
    [hasViewer, key],
  );
  const draft = useSyncExternalStore(subscribe, snapshot, () => emptyDraft);
  const postSnapshot = useCallback(
    () => posts.get(key)?.get(readDraft(key, hasViewer)),
    [hasViewer, key],
  );
  const pendingSend = useSyncExternalStore(
    subscribe,
    postSnapshot,
    () => undefined,
  );

  function submit(send: () => void | Promise<void>) {
    const revision = readDraft(key, hasViewer);
    const attempts =
      posts.get(key) ?? new Map<CommentComposerDraft, Promise<void>>();
    const pending = attempts.get(revision);
    if (pending) return pending;
    posts.set(key, attempts);
    const promise = Promise.resolve()
      .then(send)
      .then(() => {
        if (readDraft(key, hasViewer) === revision)
          saveDraft(key, emptyDraft, hasViewer);
      })
      .finally(() => {
        attempts.delete(revision);
        if (!attempts.size) posts.delete(key);
        changes.dispatchEvent(new Event(key));
      });
    attempts.set(revision, promise);
    changes.dispatchEvent(new Event(key));
    return promise;
  }

  return {
    draft,
    pendingSend,
    submit,
    update: (next: CommentComposerDraft) => {
      if (next.text || readDraft(key, hasViewer) === draft)
        saveDraft(key, next, hasViewer);
    },
  };
}
