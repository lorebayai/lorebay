"use client";

import {
  useCallback,
  useEffect,
  useEffectEvent,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import { flushSync } from "react-dom";

import { latestNavigation } from "../live/navigation-start";
import {
  bindPageReader,
  firstRetryMs,
  nextRetryMs,
  sessionAddress,
} from "../live/page-reads";
import { readerChangedHeader } from "../live/session-headers";
import {
  sessionRevision,
  sessionRevisionStorage,
} from "../live/session-revision";
import { routePath } from "../routes";
import { navigationTarget } from "../routes/web-address";
import { isUnansweredStatus } from "./action-result";
import { useDraftSession } from "./draft-session";
import { endKeptDrafts, forgetKeptDrafts } from "./kept-draft";
import { clearAllRecentVisits } from "./recent-visits";
import { forgetTypedText, hasDraftText } from "./typed-text";
import { useWebSettings } from "./web-settings";

let senderId: string | undefined;

function ownSenderId(): string {
  senderId ??= crypto.randomUUID();
  return senderId;
}

export function signOutTarget(
  webBase: string,
  next?: string,
): {
  base: string;
  basePath: string;
  signInHref: string;
} {
  const base = webBase.replace(/\/+$/u, "");
  const signIn = new URL(base + routePath("sign_in"));
  if (next !== undefined) signIn.searchParams.set("next", next);
  return {
    base,
    basePath: new URL(base).pathname.replace(/\/+$/u, ""),
    signInHref: signIn.href,
  };
}

function openSignOutChannel(basePath: string): BroadcastChannel | undefined {
  if (typeof BroadcastChannel === "undefined") return undefined;
  try {
    return new BroadcastChannel(`lorebay:sign-out:${basePath}`);
  } catch {
    return undefined;
  }
}

export function announceSignOut(basePath: string): void {
  endKeptDrafts();
  clearAllRecentVisits();
  const channel = openSignOutChannel(basePath);
  if (!channel) return;
  try {
    channel.postMessage(ownSenderId());
  } finally {
    channel.close();
  }
}

export function useSignOutListener(
  basePath: string,
  onSignOut: () => void,
): void {
  const handle = useEffectEvent(onSignOut);
  useEffect(() => {
    const channel = openSignOutChannel(basePath);
    if (!channel) return;
    const onMessage = (event: MessageEvent<unknown>) => {
      if (event.data === ownSenderId()) return;
      forgetKeptDrafts();
      clearAllRecentVisits();
      handle();
    };
    channel.addEventListener("message", onMessage);
    return () => {
      channel.removeEventListener("message", onMessage);
      channel.close();
    };
  }, [basePath]);
}

export function useSessionWatch({
  enabled,
  watchPopstate = false,
  shouldRetry,
  checkOnMount,
  stopped,
  onHide,
  onReplace,
  onLook,
}: {
  enabled: boolean;
  watchPopstate?: boolean;
  shouldRetry: boolean;
  checkOnMount: boolean;
  stopped: () => boolean;
  onHide: () => void;
  onReplace: () => void;
  onLook: (signal: AbortSignal, fromRetry: boolean) => Promise<boolean>;
}): () => void {
  const lookEvent = useEffectEvent(onLook);
  const hideEvent = useEffectEvent(onHide);
  const replaceEvent = useEffectEvent(onReplace);
  const stoppedEvent = useEffectEvent(stopped);
  const sessionCheckMs = useWebSettings().live.sessionCheckMs;
  const observedRevision = useRef<string | undefined | null>(null);
  const retryRef = useRef<() => void>(() => {});
  const retry = useCallback(() => {
    retryRef.current();
  }, []);

  useEffect(() => {
    if (!enabled) return;
    if (observedRevision.current === null)
      observedRevision.current = sessionRevision();
    let timer: ReturnType<typeof setTimeout> | undefined;
    let active: AbortController | undefined;
    let delay = firstRetryMs();
    let disposed = false;

    const isStopped = () => disposed || stoppedEvent();

    function cancel() {
      clearTimeout(timer);
      active?.abort();
      active = undefined;
    }

    function schedule(wait: number) {
      clearTimeout(timer);
      timer = setTimeout(() => void probe(shouldRetry), wait);
    }

    async function probe(fromRetry: boolean) {
      if (isStopped()) return;
      const revision = sessionRevision();
      if (revision !== observedRevision.current) {
        observedRevision.current = revision;
        cancel();
        replaceEvent();
        if (isStopped()) return;
      }
      schedule(sessionCheckMs);
      if (active !== undefined) return;
      const controller = new AbortController();
      active = controller;
      const answered = await lookEvent(controller.signal, fromRetry);
      if (active === controller) active = undefined;
      if (controller.signal.aborted || isStopped()) return;
      delay = answered ? firstRetryMs() : nextRetryMs(delay);
      if (!answered && shouldRetry) schedule(delay);
    }

    const handleLook = () => {
      delay = firstRetryMs();
      void probe(shouldRetry);
    };
    retryRef.current = handleLook;
    const handleVisibility = () => {
      if (document.visibilityState === "visible") handleLook();
    };
    const handleReplacement = (event: StorageEvent) => {
      if (event.key === sessionRevisionStorage) handleLook();
    };
    const handlePageHide = (event: PageTransitionEvent) => {
      cancel();
      if (event.persisted) hideEvent();
    };
    const handlePageShow = (event: PageTransitionEvent) => {
      if (!event.persisted) return;
      hideEvent();
      handleLook();
    };

    schedule(shouldRetry ? delay : checkOnMount ? 0 : sessionCheckMs);
    window.addEventListener("focus", handleLook);
    window.addEventListener("storage", handleReplacement);
    if (watchPopstate) window.addEventListener("popstate", handleLook);
    window.addEventListener("pagehide", handlePageHide);
    window.addEventListener("pageshow", handlePageShow);
    document.addEventListener("visibilitychange", handleVisibility);
    return () => {
      disposed = true;
      cancel();
      retryRef.current = () => {};
      window.removeEventListener("focus", handleLook);
      window.removeEventListener("storage", handleReplacement);
      if (watchPopstate) window.removeEventListener("popstate", handleLook);
      window.removeEventListener("pagehide", handlePageHide);
      window.removeEventListener("pageshow", handlePageShow);
      document.removeEventListener("visibilitychange", handleVisibility);
    };
  }, [checkOnMount, enabled, sessionCheckMs, shouldRetry, watchPopstate]);

  return retry;
}

export type SignOutState = {
  signedOut: boolean;
  draftHref?: string;
  checking?: boolean;
  restoring: boolean;
  offline: false | "offline" | "away";
  retry: () => void;
};

export function useSignOutRedirect(
  webBase: string,
  options: { reader?: string; returnPath: string; keepDraft?: boolean },
): SignOutState {
  const { returnPath, reader, keepDraft } = options;
  const { base, basePath, signInHref } = signOutTarget(webBase, returnPath);
  const returnHref =
    navigationTarget(base, returnPath, base)?.href ?? signInHref;
  const {
    current: draftSession,
    held,
    hold,
    resume,
    readGuard,
    checkpoint,
  } = useDraftSession(keepDraft ? hasDraftText : undefined);
  const signedOutRef = useRef(false);
  const [signedOut, setSignedOut] = useState(false);
  const [restoring, setRestoring] = useState(
    () => reader !== undefined && latestNavigation().kept === true,
  );
  const restoringRef = useRef(
    reader !== undefined && latestNavigation().kept === true,
  );
  const [offline, setOffline] = useState<false | "offline" | "away">(false);

  const leave = useCallback(
    (href: string, preserveDraft: boolean) => {
      if (signedOutRef.current) return false;
      if (preserveDraft && keepDraft && hold()) return true;
      signedOutRef.current = true;
      if (keepDraft) forgetTypedText();
      flushSync(() => {
        setSignedOut(true);
      });
      window.location.replace(href);
      return true;
    },
    [hold, keepDraft],
  );
  useSignOutListener(basePath, () => {
    leave(signInHref, reader !== undefined);
  });
  useLayoutEffect(() => {
    if (!keepDraft || reader === undefined) return;
    const unbind = bindPageReader({
      base,
      reader,
      hasDraft: () => draftSession.current.held === "draft" || hasDraftText(),
      readGuard,
      onEnded: (changed) => leave(changed ? returnHref : signInHref, !changed),
    });
    return () => {
      unbind();
      forgetTypedText();
    };
  }, [
    base,
    reader,
    draftSession,
    keepDraft,
    leave,
    readGuard,
    returnHref,
    signInHref,
  ]);

  const retry = useSessionWatch({
    enabled: reader !== undefined && !signedOut,
    shouldRetry: offline !== false,
    checkOnMount: restoring,
    stopped: () => signedOutRef.current,
    onHide: () => {
      restoringRef.current = true;
      flushSync(() => {
        setRestoring(true);
      });
    },
    onReplace: () => hold(true),
    onLook: async (signal) => {
      if (reader === undefined) return true;
      const { isCurrent, held: wasHeld } = checkpoint();
      const response = await fetch(sessionAddress(base, reader), {
        signal,
      }).catch(() => undefined);
      if (signal.aborted || signedOutRef.current || !isCurrent()) return false;
      if (response?.status === 401) {
        const deleted =
          response.headers.get("X-Lorebay-Account-Deleted") === "1";
        leave(
          deleted ? `${base}${routePath("account_deleted")}` : returnHref,
          !deleted && !response.headers.has(readerChangedHeader),
        );
        return false;
      }
      if (wasHeld) {
        if (response?.status !== 204) {
          setOffline(response ? "away" : "offline");
          return false;
        }
        resume();
      }
      const unanswered =
        !response ||
        isUnansweredStatus(response.status) ||
        (restoringRef.current && response.status === 500);
      if (!unanswered) {
        restoringRef.current = false;
        setOffline(false);
        setRestoring(false);
        return true;
      }
      setOffline(response ? "away" : "offline");
      return false;
    },
  });

  return {
    signedOut,
    draftHref: held === "draft" ? signInHref : undefined,
    checking: held === "checking",
    restoring,
    offline,
    retry,
  };
}
