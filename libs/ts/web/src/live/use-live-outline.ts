"use client";

import {
  useEffectEvent,
  useLayoutEffect,
  useState,
  useSyncExternalStore,
} from "react";

import { defaultWebSettings } from "../web-settings";
import {
  arrivalCount,
  combineWork,
  idleWork,
  type LiveOutlinePage,
  type Order,
  type Outline,
  OutlineFailure,
  outlineClient,
  type Person,
  requestDeadline,
  type Work,
} from "./live-outline";
import { isDroppedConnection } from "../shell/action-result";
import { outlinePresence } from "./live-outline-presence";
import type { LiveHint } from "./live-stream";

export type { LiveOutlinePage } from "./live-outline";

type Snapshot = {
  index: Outline | null;
  body: Outline | null;
  selected?: number;
  chapterUnavailable: boolean;
  people: readonly Person[];
  visible: boolean;
  paused: boolean;
  status: "ready" | "reading" | "offline" | "refused";
  arrivals: number;
};

const empty: Snapshot = {
  index: null,
  body: null,
  chapterUnavailable: false,
  people: [],
  visible: false,
  paused: false,
  status: "ready",
  arrivals: 0,
};

type Options = {
  base: string;
  live: boolean;
  presence: boolean;
  recheckMs?: number;
  rows?: number;
  onRefused: (signal: AbortSignal) => void;
};

const emptySnapshot = () => empty;
const noSubscription = () => () => {};
const refreshContent = { content: "all" } as const;

function createSession(
  page: LiveOutlinePage,
  base: string,
  recheckMs: number,
  rows: number,
) {
  const client = outlineClient(page, base, rows);
  let state: Snapshot = {
    ...empty,
    index: page.index,
    body: page.chapter ?? null,
    selected: page.selected,
  };
  let lifecycle: "idle" | "attached" | "detached" | "disposed" = "idle";
  let reportRefusal: (() => void) | undefined;
  let order: Order = page.order ?? "newest";
  let following = false;
  let pages = 1;
  let pauseFrom: Snapshot | undefined;
  let live = false;
  let presence = false;
  let pending = {
    ...idleWork,
    chapter: page.selected !== undefined && !page.chapter,
  };
  let active: AbortController | undefined;
  let accessDeadline:
    { expires: number; timer: ReturnType<typeof setTimeout> } | undefined;
  let deadlineTimer: ReturnType<typeof setTimeout> | undefined;
  const received = new WeakMap<object, number>();
  const listeners = new Set<() => void>();
  const attached = () => lifecycle === "attached";

  function show(next: Partial<Snapshot>) {
    state = { ...state, ...next };
    for (const listener of listeners) listener();
  }

  function abortWork() {
    active?.abort();
    clearAccessTimer();
  }

  const faces = outlinePresence(
    client.people,
    (people) => {
      show({ people });
    },
    refuse,
  );

  function clearAccessTimer() {
    clearTimeout(accessDeadline?.timer);
    accessDeadline = undefined;
  }

  function watchFaces() {
    if (live && presence && state.visible && !pending.access && !accessDeadline)
      faces.watch();
  }

  function finishAccess(signal: AbortSignal) {
    signal.throwIfAborted();
    if (accessDeadline && performance.now() >= accessDeadline.expires)
      throw new OutlineFailure(undefined, true);
    clearAccessTimer();
    watchFaces();
  }

  function stop() {
    if (lifecycle === "disposed") return;
    lifecycle = "disposed";
    pending = idleWork;
    pauseFrom = undefined;
    abortWork();
    clearTimeout(deadlineTimer);
    show({
      ...empty,
      selected: undefined,
      people: faces.stop(),
      status: "refused",
    });
  }

  function refuse() {
    if (!attached()) return;
    stop();
    reportRefusal?.();
  }

  function enqueue(work: Partial<Work>, run = true) {
    if (!attached()) return;
    pending = combineWork(pending, work);
    if (work.access) {
      abortWork();
      faces.stop();
    }
    if (run) void pump();
  }

  function scheduleDeadline() {
    clearTimeout(deadlineTimer);
    if (!live || !state.visible) return;
    const now = performance.now();
    const next = requestDeadline(state.index, received, now);
    if (Number.isFinite(next)) {
      deadlineTimer = setTimeout(
        () => {
          if (performance.now() >= next) enqueue(refreshContent);
          else scheduleDeadline();
        },
        Math.min(Math.ceil(next - now), 2_147_483_647),
      );
    }
  }

  // A dropped connection leaves the access check pending, for the reconnect to repeat.
  function fail(error: unknown, checkingAccess: boolean) {
    const unanswered =
      isDroppedConnection(error) ||
      (error instanceof OutlineFailure && error.unanswered);
    if (
      (checkingAccess && !unanswered) ||
      (error instanceof OutlineFailure && error.refused)
    ) {
      refuse();
      return;
    }
    if (checkingAccess) clearAccessTimer();
    show({ status: "offline" });
  }

  async function pump() {
    if (!attached() || active || (!state.visible && !pending.access)) return;
    const paused = state.paused;
    let work = paused
      ? { ...pending, content: "none" as const, more: false }
      : pending;
    if (!work.access && work.content === "none" && !work.chapter && !work.more)
      return;
    pending = paused ? { ...pending, access: false, chapter: false } : idleWork;
    const controller = new AbortController();
    const { signal } = controller;
    active = controller;
    const before = state;
    const nextPages =
      pages + Number(work.more && before.index?.next_cursor != null);
    let failed = false;
    if (work.access || work.chapter || work.more || state.status === "offline")
      show({ status: "reading" });
    try {
      if (work.access)
        accessDeadline = {
          expires: performance.now() + recheckMs,
          timer: setTimeout(refuse, recheckMs),
        };
      let next: Partial<Snapshot> = {};
      if (paused) {
        if (work.access) {
          await client.check(before, order, signal);
          finishAccess(signal);
          work = { ...work, access: false };
        }
        if (work.chapter)
          next = { body: await client.chapter(before.selected, order, signal) };
      } else if (work.content !== "none" || work.chapter || work.more) {
        const result = await client.reconcile(
          before,
          work,
          order,
          nextPages,
          pauseFrom !== undefined,
          signal,
          () => {
            signal.throwIfAborted();
            if (work.access) return;
            show({
              index: null,
              body: null,
              people: faces.clear(),
              arrivals: 0,
              status: "reading",
            });
            void faces.refresh();
          },
          following,
        );
        signal.throwIfAborted();
        next = {
          index: result.index,
          body: result.body,
          selected: result.selected,
          ...(pauseFrom && {
            arrivals: arrivalCount(pauseFrom, result.index, result.changes),
          }),
        };
        pages = nextPages;
        pauseFrom = undefined;
      }
      signal.throwIfAborted();
      if (work.access) finishAccess(signal);
      show({
        ...next,
        ...("body" in next && {
          chapterUnavailable:
            (next.selected ?? before.selected) !== undefined && !next.body,
        }),
        status: "ready",
      });
      scheduleDeadline();
    } catch (error) {
      failed = !signal.aborted;
      if (lifecycle !== "disposed") pending = combineWork(pending, work);
      if (attached() && failed) fail(error, work.access);
    } finally {
      active = undefined;
      if (!failed) void pump();
    }
  }

  function hide() {
    if (!attached()) return;
    if (!accessDeadline) abortWork();
    clearTimeout(deadlineTimer);
    show({ visible: false, people: faces.stop() });
  }

  function showPage(revalidate: boolean) {
    if (!attached() || document.visibilityState === "hidden") return;
    if (accessDeadline && performance.now() >= accessDeadline.expires) {
      refuse();
      return;
    }
    show({ visible: true });
    if (revalidate)
      enqueue({ content: "all", access: state.paused && !accessDeadline });
    else void pump();
    watchFaces();
    scheduleDeadline();
  }

  return {
    getSnapshot: () => state,
    subscribe: (listener: () => void) => {
      if (lifecycle === "disposed") return () => {};
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    },
    setSurfaces(nextLive: boolean, nextPresence: boolean) {
      if (!attached()) return;
      live = nextLive;
      presence = nextPresence;
      if (live && presence) watchFaces();
      else show({ people: faces.stop() });
      scheduleDeadline();
    },
    start(onRefused: Options["onRefused"]) {
      if (lifecycle === "disposed") return;
      lifecycle = "attached";
      const visit = new AbortController();
      reportRefusal = () => {
        onRefused(visit.signal);
      };
      const visibility = () => {
        if (document.visibilityState === "hidden") hide();
        else showPage(true);
      };
      const restore = (event: PageTransitionEvent) => {
        if (event.persisted) showPage(true);
      };
      document.addEventListener("visibilitychange", visibility);
      window.addEventListener("pagehide", hide);
      window.addEventListener("pageshow", restore);
      showPage(false);
      return () => {
        visit.abort();
        document.removeEventListener("visibilitychange", visibility);
        window.removeEventListener("pagehide", hide);
        window.removeEventListener("pageshow", restore);
        if (!attached()) return;
        hide();
        abortWork();
        lifecycle = "detached";
        // React reattaches effects on the same visit during its development check.
        queueMicrotask(() => {
          if (lifecycle === "detached") stop();
        });
      };
    },
    onHint({ kind, scopes }: LiveHint): boolean {
      if (!attached()) return false;
      if (kind === "scope_lost") {
        refuse();
        return true;
      }
      const scoped = scopes.some(
        ({ scope }) => scope === "live_view" || scope === "space",
      );
      if (
        (kind === "access" || kind === "members") &&
        scopes.some(({ scope }) => scope !== "switcher")
      ) {
        enqueue({ access: true, content: "all" });
        return kind === "access";
      }
      if (kind === "stream_error") {
        enqueue(refreshContent, !state.paused);
        return true;
      }
      if (
        kind === "resync" &&
        (scoped ||
          scopes.length === 0 ||
          scopes.some(({ scope }) => scope === "tenant"))
      ) {
        enqueue({ content: "all", access: state.paused });
        void faces.refresh();
        return true;
      }
      if (
        kind === "presence" &&
        scopes.some(({ scope }) => scope === "live_view")
      ) {
        void faces.refresh();
        return true;
      }
      if (
        kind === "open" ||
        (scoped &&
          (kind === "tasks" || kind === "requests" || kind === "files"))
      ) {
        enqueue({ content: "changes" });
        return true;
      }
      return false;
    },
    /** `follow` moves the selection on to each newer latest chapter. */
    select(number: number | undefined, follow = false) {
      const turned = follow !== following;
      following = follow;
      if (!attached()) return;
      if (number === state.selected) {
        // A read under way still follows the old way; the pump reads again.
        if (turned && !accessDeadline) abortWork();
        return;
      }
      abortWork();
      show({ selected: number, body: null, chapterUnavailable: false });
      enqueue({ chapter: true });
    },
    loadMore() {
      if (state.index?.next_cursor) enqueue({ more: true });
    },
    setOrder(next: Order) {
      if (!attached() || order === next) return;
      order = next;
      abortWork();
      enqueue(refreshContent);
    },
    refresh() {
      enqueue(refreshContent);
    },
    retry() {
      enqueue(refreshContent);
    },
    setPaused(paused: boolean) {
      if (!attached() || paused === state.paused) return;
      abortWork();
      if (paused) pauseFrom ??= state;
      show({
        paused,
        arrivals: 0,
        ...(paused && state.status === "reading" && { status: "ready" }),
      });
      if (!paused) enqueue({ content: "changes" });
    },
    stop,
  };
}

export function useLiveOutline(
  page: LiveOutlinePage | undefined,
  options: Options,
) {
  const {
    base,
    live,
    presence,
    recheckMs = defaultWebSettings.live.recheckMs,
    rows = defaultWebSettings.lists.rows,
    onRefused,
  } = options;
  const identity =
    page &&
    JSON.stringify([
      base,
      page.reader,
      page.namespaceId,
      page.namespace,
      page.spaceId,
      page.space,
      page.task,
      page.key,
      recheckMs,
      rows,
    ]);
  const [visit, setVisit] = useState<{
    identity: string;
    session: ReturnType<typeof createSession>;
  }>();
  const session = visit?.identity === identity ? visit?.session : undefined;
  if (visit?.identity !== identity) {
    setVisit(
      page && identity
        ? { identity, session: createSession(page, base, recheckMs, rows) }
        : undefined,
    );
  }
  const refused = useEffectEvent(onRefused);
  useLayoutEffect(
    () =>
      session?.start((signal) => {
        refused(signal);
      }),
    [session],
  );
  useLayoutEffect(
    () => session?.setSurfaces(live, presence),
    [live, presence, session],
  );
  const snapshot = useSyncExternalStore(
    session?.subscribe ?? noSubscription,
    session?.getSnapshot ?? emptySnapshot,
    emptySnapshot,
  );
  return { session, snapshot };
}
