"use client";

import { personFirstName } from "@lorebay/ui/person-initials";
import { useLocale, useTranslations } from "#translator";
import type {
  CommentComposerDraft,
  CommentComposerMember,
} from "@lorebay/ui/comment-composer";

type Mention = CommentComposerDraft["mentions"][number];
import type { CommentMessage, CommentRoot } from "@lorebay/ui/comment-thread";
import { formats } from "@lorebay/ui/format";
import type { WriteOutcome } from "@lorebay/ui/outcome-line";
import { personLabel } from "@lorebay/ui/person-label";
import { useSearchParams } from "next/navigation";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";

import type {
  CommentItem,
  CommentMention,
  CommentPage,
  CommentRecordKind,
} from "../../api/comments";
import { newIdempotencyKey, refusalText } from "../../shell/action-result";
import { copyText } from "../../shell/copy-text";
import type { RecordComments } from "../../views/spaces/comments/comments-panel";
import { spaceRoleName } from "../../views/spaces/spaces/members/members-model";
import {
  addCommentAction,
  deleteCommentAction,
  editCommentAction,
  removeCommentTextAction,
} from "../actions/comments";
import { networkResult } from "./network-result";
import { canActInSpace } from "./task-projection";
import { spacePeople } from "./tasks-people";
import type { RecordPinSpace } from "./use-record-pin";
import { useReadOnReturn } from "./use-read-on-return";

const tokenPattern =
  /(?<![\p{L}\p{M}\p{N}_@])@\{person:([0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12})\}/giu;

const firstName = (name: string) => personFirstName(name);

function normalizedFirst(name: string) {
  return firstName(name).normalize("NFKC").toLowerCase();
}

export function projectCommentBody(
  body: string,
  mentions: readonly CommentMention[],
): { text: string; mentions: Mention[] } {
  const byId = new Map<string, CommentMention>();
  const firstCounts = new Map<string, number>();
  for (const person of mentions) {
    const id = person.id.toLowerCase();
    if (byId.has(id)) continue;
    byId.set(id, person);
    const first = normalizedFirst(person.name);
    firstCounts.set(first, (firstCounts.get(first) ?? 0) + 1);
  }
  const projected: Mention[] = [];
  let text = "";
  let cursor = 0;
  tokenPattern.lastIndex = 0;
  for (const match of body.matchAll(tokenPattern)) {
    const index = match.index;
    const rawId = match[1];
    if (!rawId) continue;
    const person = byId.get(rawId.toLowerCase());
    if (!person) continue;
    text += body.slice(cursor, index);
    const first = normalizedFirst(person.name);
    const label =
      (firstCounts.get(first) ?? 0) > 1 ? person.name : firstName(person.name);
    const display = `@${label}`;
    const start = text.length;
    text += display;
    projected.push({ id: person.id, start, end: start + display.length });
    cursor = index + match[0].length;
  }
  text += body.slice(cursor);
  return { text, mentions: projected };
}

export function serializeCommentBody(
  text: string,
  mentions?: readonly Mention[],
): string {
  if (!mentions?.length) return text;
  const sorted = mentions
    .filter(
      (span): span is Mention & { id: string } =>
        span.id !== null &&
        span.start >= 0 &&
        span.end > span.start &&
        span.end <= text.length,
    )
    .toSorted((a, b) => b.start - a.start);
  let output = text;
  let ceiling = text.length;
  for (const span of sorted) {
    if (span.end > ceiling) continue;
    output =
      output.slice(0, span.start) +
      `@{person:${span.id}}` +
      output.slice(span.end);
    ceiling = span.start;
  }
  return output;
}

function isUnknownOutcome(code: string) {
  return code === "unavailable" || code === "idempotency.in_progress";
}

// Survives view remounts (for example on tab return) while keeping only one pending key per draft slot.
const pendingWriteKeys = new Map<string, { payloadKey: string; key: string }>();

function getWriteKey(slotKey: string, payloadKey: string): string {
  const existing = pendingWriteKeys.get(slotKey);
  if (existing?.payloadKey === payloadKey) return existing.key;
  const key = newIdempotencyKey();
  pendingWriteKeys.set(slotKey, { payloadKey, key });
  return key;
}

function mergeItems(
  existing: readonly CommentItem[],
  incoming: readonly CommentItem[],
): CommentItem[] {
  const byId = new Map<string, CommentItem>();
  for (const item of existing) byId.set(item.id, item);
  for (const item of incoming) byId.set(item.id, item);
  return Array.from(byId.values()).toSorted((a, b) => a.number - b.number);
}

function applyLocalDelete(state: LoadedState, id: string): LoadedState {
  const target = state.items.find((item) => item.id === id);
  if (!target) return state;
  const hasLiveReply =
    target.thread === null &&
    state.items.some(
      (item) => item.thread === target.number && item.state !== "deleted",
    );
  if (hasLiveReply) {
    return {
      ...state,
      items: state.items.map((item) =>
        item.id === id
          ? { ...item, state: "deleted", body: null, mentions: [] }
          : item,
      ),
    };
  }
  let removed = 1;
  const remaining = state.items.filter((item) => item.id !== id);
  const nextItems =
    target.thread !== null &&
    !remaining.some(
      (item) => item.thread === target.thread && item.state !== "deleted",
    )
      ? remaining.filter((item) => {
          const drop =
            item.number === target.thread && item.state === "deleted";
          if (drop) removed += 1;
          return !drop;
        })
      : remaining;
  return {
    ...state,
    items: nextItems,
    totalCount: Math.max(0, state.totalCount - removed),
  };
}

function lastLoadedRootNumber(
  state: LoadedState | undefined,
): number | undefined {
  if (!state) return undefined;
  let last: number | undefined;
  for (const item of state.items) {
    if (item.thread === null && (last === undefined || item.number > last)) {
      last = item.number;
    }
  }
  return last;
}

class CommentsReadError extends Error {
  readonly status: number;

  constructor(status: number) {
    super("Couldn’t load comments.");
    this.status = status;
  }
}

type LoadedState = {
  scopeKey: string;
  items: CommentItem[];
  totalCount: number;
  nextCursor: string | null;
  status: "ready" | "error";
  notFound: boolean;
  readAt: number;
};

export interface UseRecordCommentsOptions {
  enabled: boolean;
  load?: boolean;
  linkEnabled?: boolean;
  webBase: string;
  namespaceId: string;
  spaceId: string;
  space: RecordPinSpace;
  viewerId: string;
  recordKind: CommentRecordKind;
  /** Route address for the record (file UUID, entry key, proposal UUID, or task ID). */
  recordRef: string;
  /** Identifier stored on RecordComments.recordId (matches the host view's check). */
  recordId: string;
  recordLabel: string;
  /** Canonical record URL used to construct `?comment=<number>` copy links. */
  recordHref: string;
  /** Version number attached to new comments (undefined for unversioned records). */
  currentVersion?: number;
  /** Server read clock used for date labels and live refresh on change. */
  readAt: number;
  timeZone: string;
  offline: boolean;
  canWriteContent: boolean;
}

export function useRecordComments(
  options: UseRecordCommentsOptions,
): RecordComments | undefined {
  const {
    enabled,
    load = true,
    linkEnabled = true,
    webBase,
    namespaceId,
    spaceId,
    space,
    viewerId,
    recordKind,
    recordRef,
    recordId,
    recordLabel,
    recordHref,
    currentVersion,
    readAt,
    timeZone,
    offline,
    canWriteContent,
  } = options;
  const t = useTranslations();
  const locale = useLocale();
  const search = useSearchParams();
  const shouldLoad = enabled && load;
  const linkParam = linkEnabled
    ? (search.get("comment") ?? undefined)
    : undefined;
  const base = webBase.replace(/\/+$/u, "");
  const scopeKey = JSON.stringify([
    namespaceId,
    spaceId,
    viewerId,
    recordKind,
    recordRef,
  ]);
  const canPost = enabled && canActInSpace(space) && canWriteContent;
  const canModerate = enabled && space.role === "owner";

  const [loaded, setLoaded] = useState<LoadedState>();
  const [membersState, setMembersState] = useState<{
    scopeKey: string;
    status: "ready" | "error";
    items?: readonly CommentComposerMember[];
  }>();
  const [membersAttempt, setMembersAttempt] = useState(0);
  const [outcomesState, setOutcomesState] = useState<{
    scopeKey: string;
    entries: ReadonlyMap<string | undefined, WriteOutcome>;
  }>();
  const [sanitizedState, setSanitizedState] = useState<{
    scopeKey: string;
    entries: ReadonlyMap<string, string>;
  }>();
  const [manualCopyState, setManualCopyState] = useState<{
    scopeKey: string;
    commentId: string;
    url: string;
    attempt: number;
  }>();

  const requestSeq = useRef(0);
  const readAbort = useRef<AbortController | undefined>(undefined);
  const membersAbort = useRef<AbortController | undefined>(undefined);
  const loadedRef = useRef<LoadedState | undefined>(undefined);
  const pagingLinkRef = useRef<string | undefined>(undefined);
  const lastRefreshKey = useRef<string | undefined>(undefined);
  const activeScopeRef = useRef(scopeKey);
  const readScope = shouldLoad && !offline ? scopeKey : undefined;
  const activeReadScope = useRef(readScope);

  useEffect(() => {
    activeReadScope.current = readScope;
  }, [readScope]);

  useEffect(() => {
    loadedRef.current = loaded?.scopeKey === scopeKey ? loaded : undefined;
  }, [loaded, scopeKey]);

  useEffect(() => {
    if (activeScopeRef.current === scopeKey) return;
    activeScopeRef.current = scopeKey;
    pagingLinkRef.current = undefined;
    lastRefreshKey.current = undefined;
  }, [scopeKey]);

  const fetchPage = useCallback(
    async (cursor: string | undefined, signal: AbortSignal) => {
      const params = new URLSearchParams({
        namespace: namespaceId,
        space: spaceId,
        recordKind,
        record: recordRef,
      });
      if (cursor) params.set("cursor", cursor);
      const response = await fetch(
        `${base}/web/comments?${params.toString()}`,
        {
          signal,
          cache: "no-store",
        },
      );
      signal.throwIfAborted();
      if (response.status === 401) {
        window.location.reload();
        return new Promise<never>(() => {});
      }
      if (!response.ok) throw new CommentsReadError(response.status);
      return (await response.json()) as CommentPage;
    },
    [base, namespaceId, recordKind, recordRef, spaceId],
  );

  const readPages = useCallback(
    async (
      minCount: number,
      clock: number,
      untilId?: string,
      fallback?: CommentItem,
      throughRoot?: number,
    ) => {
      if (activeReadScope.current !== scopeKey) return;
      readAbort.current?.abort();
      const controller = new AbortController();
      readAbort.current = controller;
      const seq = ++requestSeq.current;
      try {
        let items: CommentItem[] = [];
        let cursor: string | undefined;
        let totalCount = 0;
        const seenCursors = new Set<string>();
        do {
          const page = await fetchPage(cursor, controller.signal);
          if (controller.signal.aborted || seq !== requestSeq.current) return;
          totalCount = page.count;
          items = mergeItems(items, page.items);
          const next = page.next_cursor;
          if (!next || seenCursors.has(next)) {
            cursor = undefined;
            break;
          }
          seenCursors.add(next);
          cursor = next;
        } while (
          items.length < minCount ||
          (throughRoot !== undefined &&
            !items.some(
              (item) => item.thread === null && item.number >= throughRoot,
            )) ||
          (untilId !== undefined && !items.some((item) => item.id === untilId))
        );
        setLoaded({
          scopeKey,
          items,
          totalCount,
          nextCursor: cursor ?? null,
          status: "ready",
          notFound: false,
          readAt: clock,
        });
      } catch (error) {
        if (controller.signal.aborted || seq !== requestSeq.current) return;
        const notFound =
          error instanceof CommentsReadError && error.status === 404;
        setLoaded((current) => {
          if (
            current?.scopeKey === scopeKey &&
            current.status === "ready" &&
            !notFound
          ) {
            if (!fallback) return current;
            const items = mergeItems(current.items, [fallback]);
            return {
              ...current,
              items,
              totalCount: Math.max(current.totalCount, items.length),
            };
          }
          if (fallback && !notFound) {
            return {
              scopeKey,
              items: [fallback],
              totalCount: 1,
              nextCursor: null,
              status: "ready",
              notFound: false,
              readAt: clock,
            };
          }
          return {
            scopeKey,
            items: [],
            totalCount: 0,
            nextCursor: null,
            status: "error",
            notFound,
            readAt: clock,
          };
        });
      }
    },
    [fetchPage, scopeKey],
  );

  useEffect(() => {
    if (!shouldLoad || offline) {
      lastRefreshKey.current = undefined;
      pagingLinkRef.current = undefined;
      readAbort.current?.abort();
      return;
    }
    const key = JSON.stringify([scopeKey, readAt]);
    if (lastRefreshKey.current === key) return;
    const sameScope = loadedRef.current?.scopeKey === scopeKey;
    if (sameScope && loadedRef.current?.notFound) return;
    const minCount = sameScope ? (loadedRef.current?.items.length ?? 0) : 0;
    const throughRoot = sameScope
      ? lastLoadedRootNumber(loadedRef.current)
      : undefined;
    const timer = window.setTimeout(() => {
      lastRefreshKey.current = key;
      void readPages(minCount, readAt, undefined, undefined, throughRoot);
    }, 0);
    return () => {
      window.clearTimeout(timer);
    };
  }, [shouldLoad, offline, readAt, readPages, scopeKey]);

  useEffect(
    () => () => {
      readAbort.current?.abort();
      membersAbort.current?.abort();
    },
    [scopeKey],
  );

  const onFocusRefresh = useCallback(() => {
    if (!shouldLoad || offline) return;
    const current = loadedRef.current;
    if (current?.notFound) return;
    void readPages(
      current?.items.length ?? 0,
      readAt,
      undefined,
      undefined,
      lastLoadedRootNumber(current),
    );
  }, [shouldLoad, offline, readAt, readPages]);

  useReadOnReturn(shouldLoad && !offline, onFocusRefresh);

  useEffect(() => {
    if (!shouldLoad || !canPost || offline) return;
    membersAbort.current?.abort();
    const controller = new AbortController();
    membersAbort.current = controller;
    const params = new URLSearchParams({
      namespace: namespaceId,
      space: spaceId,
    });
    void (async () => {
      try {
        const response = await fetch(
          `${base}/web/space-people?${params.toString()}`,
          { signal: controller.signal },
        );
        controller.signal.throwIfAborted();
        if (!response.ok) {
          setMembersState({ scopeKey, status: "error" });
          return;
        }
        const body: unknown = await response.json();
        controller.signal.throwIfAborted();
        const parsed = spacePeople.safeParse(body);
        if (!parsed.success) {
          setMembersState({ scopeKey, status: "error" });
          return;
        }
        const items: CommentComposerMember[] = parsed.data.items
          .filter((person) => person.id !== viewerId)
          .map((person) => ({
            id: person.id,
            name: person.name,
            username: person.username,
            role: spaceRoleName(t, person.role),
          }));
        setMembersState({ scopeKey, status: "ready", items });
      } catch {
        if (!controller.signal.aborted) {
          setMembersState({ scopeKey, status: "error" });
        }
      }
    })();
    return () => {
      controller.abort();
    };
  }, [
    base,
    canPost,
    membersAttempt,
    namespaceId,
    offline,
    scopeKey,
    shouldLoad,
    spaceId,
    t,
    viewerId,
  ]);

  const currentLoaded = loaded?.scopeKey === scopeKey ? loaded : undefined;
  const currentMembersState =
    membersState?.scopeKey === scopeKey ? membersState : undefined;
  const currentMembers =
    currentMembersState?.status === "ready"
      ? currentMembersState.items
      : undefined;
  const membersFailed = currentMembersState?.status === "error";
  const currentOutcomes =
    outcomesState?.scopeKey === scopeKey ? outcomesState.entries : undefined;
  const currentSanitized =
    sanitizedState?.scopeKey === scopeKey ? sanitizedState.entries : undefined;

  const setOutcome = useCallback(
    (key: string | undefined, outcome: WriteOutcome | undefined) => {
      setOutcomesState((current) => {
        const next = new Map(
          current?.scopeKey === scopeKey ? current.entries : undefined,
        );
        if (outcome) next.set(key, outcome);
        else next.delete(key);
        return { scopeKey, entries: next };
      });
    },
    [scopeKey],
  );

  const setSanitized = useCallback(
    (id: string, notice: string | undefined) => {
      setSanitizedState((current) => {
        const next = new Map(
          current?.scopeKey === scopeKey ? current.entries : undefined,
        );
        if (notice) next.set(id, notice);
        else next.delete(id);
        return { scopeKey, entries: next };
      });
    },
    [scopeKey],
  );

  const onReadMore = useCallback(async () => {
    const current = loadedRef.current;
    const cursor = current?.nextCursor;
    if (activeReadScope.current !== scopeKey || !cursor) return;
    const controller = new AbortController();
    const seq = ++requestSeq.current;
    readAbort.current?.abort();
    readAbort.current = controller;
    const page = await fetchPage(cursor, controller.signal);
    if (controller.signal.aborted || seq !== requestSeq.current) return;
    const nextCursor =
      page.next_cursor && page.next_cursor !== cursor ? page.next_cursor : null;
    setLoaded((state) => {
      const baseItems = state?.scopeKey === scopeKey ? state.items : [];
      return {
        scopeKey,
        items: mergeItems(baseItems, page.items),
        totalCount: page.count,
        nextCursor,
        status: "ready",
        notFound: false,
        readAt: state?.scopeKey === scopeKey ? state.readAt : readAt,
      };
    });
  }, [fetchPage, readAt, scopeKey]);

  const linkedMatch = useMemo(() => {
    if (!linkParam || !currentLoaded) return undefined;
    return currentLoaded.items.find(
      (item) => String(item.number) === linkParam || item.id === linkParam,
    );
  }, [currentLoaded, linkParam]);

  useEffect(() => {
    if (
      !shouldLoad ||
      offline ||
      !linkParam ||
      !currentLoaded ||
      currentLoaded.status !== "ready" ||
      linkedMatch ||
      !currentLoaded.nextCursor
    )
      return;
    const marker = `${scopeKey}:${linkParam}:${currentLoaded.nextCursor}`;
    if (pagingLinkRef.current === marker) return;
    const timer = window.setTimeout(() => {
      pagingLinkRef.current = marker;
      void onReadMore().catch(() => {
        pagingLinkRef.current = undefined;
      });
    }, 0);
    return () => {
      window.clearTimeout(timer);
    };
  }, [
    currentLoaded,
    linkParam,
    linkedMatch,
    offline,
    onReadMore,
    scopeKey,
    shouldLoad,
  ]);

  const numberById = useMemo(() => {
    const map = new Map<string, string>();
    for (const item of currentLoaded?.items ?? []) {
      map.set(item.id, String(item.number));
    }
    return map;
  }, [currentLoaded]);

  const comments = useMemo<CommentRoot[]>(() => {
    if (!currentLoaded) return [];
    const format = formats(locale, timeZone);
    const clock = currentLoaded.readAt;
    const project = (item: CommentItem): CommentMessage => {
      const deleted = item.state === "deleted";
      const removed = item.state === "text_removed";
      const parsed =
        !deleted && !removed && item.body !== null
          ? projectCommentBody(item.body, item.mentions)
          : { text: "", mentions: [] };
      const edited =
        !deleted && !removed && item.edited_at
          ? format.date(item.edited_at, clock)
          : undefined;
      const versionLabel =
        !deleted && item.version && !item.version.is_latest
          ? t("web.comments.versionTag", { version: item.version.number })
          : undefined;
      return {
        id: item.id,
        author: {
          id: item.author.id,
          name: personLabel(t, item.author),
        },
        age: format.date(item.created_at, clock),
        dateTime: item.created_at,
        text: parsed.text,
        mentions: parsed.mentions.length ? parsed.mentions : undefined,
        edited,
        deleted: deleted || undefined,
        versionLabel,
        removedText: removed
          ? {
              by: item.removed_by
                ? personLabel(t, item.removed_by)
                : t("web.comments.panel.unknownRemover"),
              on: item.removed_at ? format.date(item.removed_at, clock) : "",
            }
          : undefined,
        sanitizationNotice: currentSanitized?.get(item.id),
      };
    };

    const repliesByRoot = new Map<number, CommentMessage[]>();
    const roots: { number: number; message: CommentRoot }[] = [];
    for (const item of currentLoaded.items) {
      if (item.thread === null) {
        roots.push({ number: item.number, message: project(item) });
      } else {
        const list = repliesByRoot.get(item.thread) ?? [];
        list.push(project(item));
        repliesByRoot.set(item.thread, list);
      }
    }
    return roots.map(({ number, message }) => {
      const replies = repliesByRoot.get(number);
      return replies?.length ? { ...message, replies } : message;
    });
  }, [currentLoaded, currentSanitized, locale, t, timeZone]);

  const onSend = useCallback<NonNullable<RecordComments["onSend"]>>(
    async (message) => {
      const replyNumber = message.replyToId
        ? numberById.get(message.replyToId)
        : undefined;
      if (message.replyToId && !replyNumber) {
        const fallback = t("web.comments.panel.unavailable");
        setOutcome(message.replyToId, { kind: "refused", message: fallback });
        throw new Error(fallback);
      }
      const body = serializeCommentBody(message.text, message.mentions);
      const slotKey = JSON.stringify([
        scopeKey,
        "add",
        message.replyToId ?? null,
      ]);
      const payloadKey = JSON.stringify([currentVersion ?? null, body]);
      const idempotencyKey = getWriteKey(slotKey, payloadKey);
      const result = await networkResult(() =>
        addCommentAction({
          namespace: namespaceId,
          space: spaceId,
          recordKind,
          record: recordRef,
          viewer: viewerId,
          idempotencyKey,
          body,
          ...(replyNumber ? { replyTo: Number(replyNumber) } : {}),
          ...(currentVersion !== undefined ? { version: currentVersion } : {}),
        }),
      );
      if (!result.ok) {
        const unknown = isUnknownOutcome(result.code);
        if (!unknown) pendingWriteKeys.delete(slotKey);
        const text =
          refusalText(t, result) ?? t("web.comments.panel.unavailable");
        setOutcome(message.replyToId, {
          kind: unknown ? "unknown" : "refused",
          message: text,
        });
        throw new Error(text);
      }
      pendingWriteKeys.delete(slotKey);
      setOutcome(message.replyToId, undefined);
      const createdId = result.value.comment.id;
      setSanitized(
        createdId,
        result.value.removed.length
          ? result.value.removed.join(" ")
          : undefined,
      );
      await readPages(
        Math.max(loadedRef.current?.items.length ?? 0, 1),
        readAt,
        createdId,
        result.value.comment,
        lastLoadedRootNumber(loadedRef.current),
      );
      return createdId;
    },
    [
      currentVersion,
      namespaceId,
      numberById,
      readAt,
      readPages,
      recordKind,
      recordRef,
      scopeKey,
      setOutcome,
      setSanitized,
      spaceId,
      t,
      viewerId,
    ],
  );

  const onEdit = useCallback<NonNullable<RecordComments["onEdit"]>>(
    async (id, text, metadata) => {
      const comment = numberById.get(id);
      if (!comment) throw new Error(t("web.comments.panel.unavailable"));
      const body = serializeCommentBody(text, metadata?.mentions);
      const slotKey = JSON.stringify([scopeKey, "edit", id]);
      const idempotencyKey = getWriteKey(slotKey, body);
      const result = await networkResult(() =>
        editCommentAction({
          namespace: namespaceId,
          space: spaceId,
          recordKind,
          record: recordRef,
          viewer: viewerId,
          idempotencyKey,
          comment,
          body,
        }),
      );
      if (!result.ok) {
        if (!isUnknownOutcome(result.code)) pendingWriteKeys.delete(slotKey);
        throw new Error(
          refusalText(t, result) ?? t("web.comments.panel.unavailable"),
        );
      }
      pendingWriteKeys.delete(slotKey);
      setSanitized(
        id,
        result.value.removed.length
          ? result.value.removed.join(" ")
          : undefined,
      );
      await readPages(
        loadedRef.current?.items.length ?? 0,
        readAt,
        undefined,
        result.value.comment,
        lastLoadedRootNumber(loadedRef.current),
      );
    },
    [
      namespaceId,
      numberById,
      readAt,
      readPages,
      recordKind,
      recordRef,
      scopeKey,
      setSanitized,
      spaceId,
      t,
      viewerId,
    ],
  );

  const onDelete = useCallback<NonNullable<RecordComments["onDelete"]>>(
    async (id) => {
      const comment = numberById.get(id);
      if (!comment) throw new Error(t("web.comments.panel.unavailable"));
      const slotKey = JSON.stringify([scopeKey, "delete", id]);
      const idempotencyKey = getWriteKey(slotKey, "");
      const result = await networkResult(() =>
        deleteCommentAction({
          namespace: namespaceId,
          space: spaceId,
          recordKind,
          record: recordRef,
          viewer: viewerId,
          idempotencyKey,
          comment,
        }),
      );
      if (!result.ok) {
        if (!isUnknownOutcome(result.code)) pendingWriteKeys.delete(slotKey);
        throw new Error(
          refusalText(t, result) ?? t("web.comments.panel.unavailable"),
        );
      }
      pendingWriteKeys.delete(slotKey);
      setSanitized(id, undefined);
      setManualCopyState((current) =>
        current?.scopeKey === scopeKey && current.commentId === id
          ? undefined
          : current,
      );
      const nextAfterDelete = loadedRef.current
        ? applyLocalDelete(loadedRef.current, id)
        : undefined;
      setLoaded((current) =>
        current?.scopeKey === scopeKey
          ? applyLocalDelete(current, id)
          : current,
      );
      await readPages(
        nextAfterDelete?.items.length ?? 0,
        readAt,
        undefined,
        undefined,
        lastLoadedRootNumber(nextAfterDelete),
      );
    },
    [
      namespaceId,
      numberById,
      readAt,
      readPages,
      recordKind,
      recordRef,
      scopeKey,
      setSanitized,
      spaceId,
      t,
      viewerId,
    ],
  );

  const onRemoveText = useCallback<NonNullable<RecordComments["onRemoveText"]>>(
    async (id) => {
      const comment = numberById.get(id);
      if (!comment) throw new Error(t("web.comments.panel.unavailable"));
      const slotKey = JSON.stringify([scopeKey, "remove", id]);
      const idempotencyKey = getWriteKey(slotKey, "");
      const result = await networkResult(() =>
        removeCommentTextAction({
          namespace: namespaceId,
          space: spaceId,
          recordKind,
          record: recordRef,
          viewer: viewerId,
          idempotencyKey,
          comment,
          confirm: true,
        }),
      );
      if (!result.ok) {
        if (!isUnknownOutcome(result.code)) pendingWriteKeys.delete(slotKey);
        throw new Error(
          refusalText(t, result) ?? t("web.comments.panel.unavailable"),
        );
      }
      pendingWriteKeys.delete(slotKey);
      setSanitized(id, undefined);
      await readPages(
        loadedRef.current?.items.length ?? 0,
        readAt,
        undefined,
        result.value.comment,
        lastLoadedRootNumber(loadedRef.current),
      );
    },
    [
      namespaceId,
      numberById,
      readAt,
      readPages,
      recordKind,
      recordRef,
      scopeKey,
      setSanitized,
      spaceId,
      t,
      viewerId,
    ],
  );

  const onCopyLink = useCallback(
    async (commentId: string) => {
      const number = numberById.get(commentId);
      if (!number) return;
      const url = new URL(recordHref, webBase);
      url.searchParams.set("comment", number);
      try {
        await copyText(url.href);
        setManualCopyState(undefined);
      } catch (error) {
        setManualCopyState((current) => ({
          scopeKey,
          commentId,
          url: url.href,
          attempt: (current?.attempt ?? 0) + 1,
        }));
        throw error;
      }
    },
    [numberById, recordHref, scopeKey, webBase],
  );

  const onDismissManualCopy = useCallback(() => {
    setManualCopyState((current) =>
      current?.scopeKey === scopeKey ? undefined : current,
    );
  }, [scopeKey]);

  const onRetry = useCallback(() => {
    void readPages(
      loadedRef.current?.items.length ?? 0,
      readAt,
      undefined,
      undefined,
      lastLoadedRootNumber(loadedRef.current),
    );
  }, [readAt, readPages]);

  const onRetryMembers = useCallback(() => {
    setMembersState(undefined);
    setMembersAttempt((attempt) => attempt + 1);
  }, []);

  if (!enabled) return undefined;

  const status: RecordComments["status"] = offline
    ? "offline"
    : !currentLoaded
      ? "loading"
      : currentLoaded.status;

  const readOnlyReason =
    space.role === "viewer"
      ? ""
      : space.closed === "archived"
        ? t("web.comments.panel.readOnlyArchived")
        : space.closed === "held"
          ? t("web.comments.panel.readOnlyHeld")
          : !space.role || !canWriteContent
            ? t("web.comments.panel.readOnly")
            : undefined;

  const unavailableLink = Boolean(
    linkParam &&
    (currentLoaded?.notFound ||
      (currentLoaded?.status === "ready" &&
        !linkedMatch &&
        currentLoaded.nextCursor === null)),
  );

  return {
    namespaceId,
    recordId,
    recordLabel,
    viewerId,
    comments,
    totalCount:
      currentLoaded?.status === "ready" ? currentLoaded.totalCount : undefined,
    members: currentMembers,
    membersFailed,
    onRetryMembers: canPost ? onRetryMembers : undefined,
    status,
    outcomes: currentOutcomes,
    readOnlyReason,
    linkedCommentId: linkedMatch?.id,
    unavailableLink,
    manualCopyLink:
      manualCopyState?.scopeKey === scopeKey
        ? { url: manualCopyState.url, attempt: manualCopyState.attempt }
        : undefined,
    onDismissManualCopy,
    onSend: canPost ? onSend : undefined,
    onEdit: canPost ? onEdit : undefined,
    onDelete: canPost ? onDelete : undefined,
    onRemoveText: canModerate && !offline ? onRemoveText : undefined,
    onReadMore: currentLoaded?.nextCursor && !offline ? onReadMore : undefined,
    onCopyLink,
    onRetry: currentLoaded?.notFound ? undefined : onRetry,
  };
}
