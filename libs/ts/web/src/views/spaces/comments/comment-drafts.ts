import type { CommentComposerDraft } from "@lorebay/ui/comment-composer";
import { useCallback, useState, useSyncExternalStore } from "react";

const emptyDraft: CommentComposerDraft = { text: "", mentions: [] };
const drafts = new Map<string, CommentComposerDraft>();
const changes = new EventTarget();
const posts = new Map<string, Map<CommentComposerDraft, Promise<void>>>();

function readDraft(key: string): CommentComposerDraft {
  const current = drafts.get(key);
  if (current) return current;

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
      drafts.set(key, draft);
      return draft;
    }
  } catch {
    return emptyDraft;
  }
  return emptyDraft;
}

function saveDraft(key: string, draft: CommentComposerDraft) {
  drafts.set(key, draft);
  try {
    if (draft.text) {
      const values = new URLSearchParams({ text: draft.text });
      for (const { start, end, id } of draft.mentions) {
        values.append("mention", `${String(start)},${String(end)},${id ?? ""}`);
      }
      window.localStorage.setItem(key, values.toString());
    } else window.localStorage.removeItem(key);
  } catch {
    // Storage can be unavailable inside an embedded workspace.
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
  const [localDraft, setLocalDraft] =
    useState<CommentComposerDraft>(emptyDraft);
  const [localPending, setLocalPending] = useState<Promise<void>>();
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
      if (!hasViewer) return () => {};
      changes.addEventListener(key, listener);
      return () => {
        changes.removeEventListener(key, listener);
      };
    },
    [hasViewer, key],
  );
  const snapshot = useCallback(
    () => (hasViewer ? readDraft(key) : emptyDraft),
    [hasViewer, key],
  );
  const storedDraft = useSyncExternalStore(
    subscribe,
    snapshot,
    () => emptyDraft,
  );
  const postSnapshot = useCallback(
    () => (hasViewer ? posts.get(key)?.get(readDraft(key)) : undefined),
    [hasViewer, key],
  );
  const storedPendingSend = useSyncExternalStore(
    subscribe,
    postSnapshot,
    () => undefined,
  );
  const draft = hasViewer ? storedDraft : localDraft;
  const pendingSend = hasViewer ? storedPendingSend : localPending;

  function submit(send: () => void | Promise<void>) {
    if (!hasViewer) {
      if (localPending) return localPending;
      const revision = localDraft;
      const promise = Promise.resolve()
        .then(send)
        .then(() => {
          setLocalDraft((current) =>
            current === revision ? emptyDraft : current,
          );
        })
        .finally(() => {
          setLocalPending((current) =>
            current === promise ? undefined : current,
          );
        });
      setLocalPending(promise);
      return promise;
    }
    const revision = readDraft(key);
    const attempts =
      posts.get(key) ?? new Map<CommentComposerDraft, Promise<void>>();
    const pending = attempts.get(revision);
    if (pending) return pending;
    posts.set(key, attempts);
    const promise = Promise.resolve()
      .then(send)
      .then(() => {
        if (readDraft(key) === revision) saveDraft(key, emptyDraft);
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
      if (!hasViewer) {
        setLocalDraft(next);
        return;
      }
      if (next.text || readDraft(key) === draft) saveDraft(key, next);
    },
  };
}
