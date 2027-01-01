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

type EditDraftState = {
  editingId?: string;
  drafts: ReadonlyMap<string, CommentComposerDraft>;
};

const emptyEditState: EditDraftState = { drafts: new Map() };
const editDraftStore = new Map<string, EditDraftState>();
const editChanges = new EventTarget();

function editDraftKey(
  namespace: string,
  record: string,
  viewer: string,
): string {
  return ["lorebay.comment-edit", viewer, namespace, record]
    .map(encodeURIComponent)
    .join(":");
}

function editDraftOwnerPrefix(viewer: string): string {
  return `${["lorebay.comment-edit", viewer].map(encodeURIComponent).join(":")}:`;
}

/** Whether this tab holds any unsaved comment edit for this person, which a full page load drops. */
export function hasAnyCommentEditDraft(viewer: string): boolean {
  const prefix = editDraftOwnerPrefix(viewer);
  for (const [key, state] of editDraftStore) {
    if (key.startsWith(prefix) && state.drafts.size > 0) return true;
  }
  return false;
}

/** Whether this tab holds an unsaved comment edit on this record, which a full page load drops. */
export function hasCommentEditDraft(
  namespace: string,
  record: string,
  viewer: string,
): boolean {
  const state = editDraftStore.get(editDraftKey(namespace, record, viewer));
  return Boolean(state && state.drafts.size > 0);
}

/** Keeps open comment edit drafts across view refreshes within the same tab. */
export function useCommentEditDrafts(
  namespace: string,
  record: string,
  viewer: string,
) {
  const key = editDraftKey(namespace, record, viewer);
  const subscribe = useCallback(
    (listener: () => void) => {
      editChanges.addEventListener(key, listener);
      return () => {
        editChanges.removeEventListener(key, listener);
      };
    },
    [key],
  );
  const snapshot = useCallback(
    () => editDraftStore.get(key) ?? emptyEditState,
    [key],
  );
  const state = useSyncExternalStore(subscribe, snapshot, () => emptyEditState);
  const setEditingId = useCallback(
    (editingId: string | undefined) => {
      const current = editDraftStore.get(key) ?? emptyEditState;
      editDraftStore.set(key, { ...current, editingId });
      editChanges.dispatchEvent(new Event(key));
    },
    [key],
  );
  const setDraft = useCallback(
    (id: string, draft: CommentComposerDraft | undefined) => {
      const current = editDraftStore.get(key) ?? emptyEditState;
      const drafts = new Map(current.drafts);
      if (draft) drafts.set(id, draft);
      else drafts.delete(id);
      editDraftStore.set(key, { ...current, drafts });
      editChanges.dispatchEvent(new Event(key));
    },
    [key],
  );
  return {
    editingId: state.editingId,
    drafts: state.drafts,
    setEditingId,
    setDraft,
  };
}
