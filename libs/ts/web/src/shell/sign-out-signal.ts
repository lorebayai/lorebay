"use client";

import { useEffect, useEffectEvent, useState } from "react";
import { flushSync } from "react-dom";

import { routePath } from "../routes";
import { isUnansweredStatus } from "./action-result";

let senderId: string | undefined;

function ownSenderId(): string {
  senderId ??= crypto.randomUUID();
  return senderId;
}

function isExternalSignOut(data: unknown): boolean {
  return (
    typeof data === "object" &&
    data !== null &&
    "type" in data &&
    data.type === "signed_out" &&
    (!("sender" in data) || data.sender !== ownSenderId())
  );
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
    channel.postMessage({ type: "signed_out", sender: ownSenderId() });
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
      if (isExternalSignOut(event.data)) handle();
    };
    channel.addEventListener("message", onMessage);
    return () => {
      channel.removeEventListener("message", onMessage);
      channel.close();
    };
  }, [basePath]);
}

export function useSignOutRedirect(
  webBase: string,
  options?: { reader?: string; returnPath?: string },
): boolean {
  const { base, basePath, signInHref } = signOutTarget(
    webBase,
    options?.returnPath,
  );
  const reader = options?.reader;
  const [hidden, setHidden] = useState(false);
  useSignOutListener(basePath, () => {
    flushSync(() => {
      setHidden(true);
    });
    window.location.replace(signInHref);
  });
  useEffect(() => {
    if (reader === undefined) return;
    let active: AbortController | undefined;
    let signedOut = false;

    const stop = () => {
      active?.abort();
      active = undefined;
    };

    const check = (restoring = false) => {
      if (signedOut || document.visibilityState === "hidden" || active) return;
      const controller = new AbortController();
      active = controller;
      const url = new URL(base + "/web/counts");
      url.searchParams.set("reader", reader);
      void fetch(url, { signal: controller.signal })
        .then((response) => {
          if (controller.signal.aborted) return;
          if (response.status === 401) {
            signedOut = true;
            flushSync(() => {
              setHidden(true);
            });
            window.location.reload();
            return;
          }
          if (restoring && !isUnansweredStatus(response.status))
            setHidden(false);
        })
        .catch(() => undefined)
        .finally(() => {
          if (active === controller) active = undefined;
        });
    };

    const onLook = () => {
      check();
    };
    const onVisibility = () => {
      if (document.visibilityState === "visible") check();
      else stop();
    };
    const onPageHide = (event: PageTransitionEvent) => {
      stop();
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
      check(true);
    };

    window.addEventListener("focus", onLook);
    window.addEventListener("pagehide", onPageHide);
    window.addEventListener("pageshow", onPageShow);
    document.addEventListener("visibilitychange", onVisibility);
    return () => {
      stop();
      window.removeEventListener("focus", onLook);
      window.removeEventListener("pagehide", onPageHide);
      window.removeEventListener("pageshow", onPageShow);
      document.removeEventListener("visibilitychange", onVisibility);
    };
  }, [base, reader]);
  return hidden;
}
