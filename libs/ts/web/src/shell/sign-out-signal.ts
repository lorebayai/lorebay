"use client";

import { useEffect, useEffectEvent, useRef, useState } from "react";
import { flushSync } from "react-dom";

import { firstRetryMs, nextRetryMs } from "../live/page-reads";
import { routePath } from "../routes";
import { isUnansweredStatus } from "./action-result";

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
      if (event.data !== ownSenderId()) handle();
    };
    channel.addEventListener("message", onMessage);
    return () => {
      channel.removeEventListener("message", onMessage);
      channel.close();
    };
  }, [basePath]);
}

export type SignOutState = {
  hidden: boolean;
  offline: false | "offline" | "away";
  retry: () => void;
};

export function useSignOutRedirect(
  webBase: string,
  options?: { reader?: string; returnPath?: string },
): SignOutState {
  const returnPath = options?.returnPath;
  const { base, basePath, signInHref } = signOutTarget(webBase, returnPath);
  const reader = options?.reader;
  const [hidden, setHidden] = useState(false);
  const [offline, setOffline] = useState<false | "offline" | "away">(false);
  const retryRef = useRef<() => void>(() => {});
  const retry = () => {
    retryRef.current();
  };
  useSignOutListener(basePath, () => {
    flushSync(() => {
      setHidden(true);
    });
    window.location.replace(signInHref);
  });
  useEffect(() => {
    if (reader === undefined) return;
    let timer: ReturnType<typeof setTimeout> | undefined;
    let active: AbortController | undefined;
    let delay = firstRetryMs;
    let signedOut = false;
    let disposed = false;
    let needRetry = false;

    const stopped = () => disposed || signedOut;

    const cancel = () => {
      clearTimeout(timer);
      timer = undefined;
      active?.abort();
      active = undefined;
    };

    const schedule = () => {
      if (
        stopped() ||
        !needRetry ||
        document.visibilityState === "hidden" ||
        timer !== undefined ||
        active !== undefined
      )
        return;
      timer = setTimeout(() => {
        timer = undefined;
        check();
      }, delay);
    };

    const check = () => {
      if (stopped() || document.visibilityState === "hidden" || active) return;
      clearTimeout(timer);
      timer = undefined;
      const controller = new AbortController();
      active = controller;
      const url = new URL(base + "/web/counts");
      url.searchParams.set("reader", reader);
      void fetch(url, { signal: controller.signal })
        .then((response) => {
          if (controller.signal.aborted || stopped()) return;
          if (response.status === 401) {
            signedOut = true;
            flushSync(() => {
              setHidden(true);
            });
            if (returnPath !== undefined)
              window.location.replace(
                new URL(returnPath, new URL(base).origin).href,
              );
            else window.location.reload();
            return;
          }
          if (!isUnansweredStatus(response.status)) {
            needRetry = false;
            setOffline(false);
            setHidden(false);
            return;
          }
          needRetry = true;
          setOffline("away");
          delay = nextRetryMs(delay);
        })
        .catch(() => {
          if (controller.signal.aborted || stopped()) return;
          needRetry = true;
          setOffline("offline");
          delay = nextRetryMs(delay);
        })
        .finally(() => {
          if (active === controller) active = undefined;
          schedule();
        });
    };

    retryRef.current = () => {
      delay = firstRetryMs;
      check();
    };
    const onLook = () => {
      delay = firstRetryMs;
      check();
    };
    const onVisibility = () => {
      if (document.visibilityState === "visible") onLook();
      else cancel();
    };
    const onPageHide = (event: PageTransitionEvent) => {
      cancel();
      if (event.persisted) {
        flushSync(() => {
          setHidden(true);
        });
      }
    };
    const onPageShow = (event: PageTransitionEvent) => {
      if (!event.persisted) return;
      flushSync(() => {
        setHidden(true);
      });
      onLook();
    };

    window.addEventListener("focus", onLook);
    window.addEventListener("pagehide", onPageHide);
    window.addEventListener("pageshow", onPageShow);
    document.addEventListener("visibilitychange", onVisibility);
    return () => {
      disposed = true;
      cancel();
      retryRef.current = () => {};
      window.removeEventListener("focus", onLook);
      window.removeEventListener("pagehide", onPageHide);
      window.removeEventListener("pageshow", onPageShow);
      document.removeEventListener("visibilitychange", onVisibility);
    };
  }, [base, reader, returnPath]);
  return { hidden, offline, retry };
}
