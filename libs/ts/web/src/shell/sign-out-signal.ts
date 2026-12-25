"use client";

import { useEffect, useEffectEvent, useState } from "react";
import { flushSync } from "react-dom";

import { routePath } from "../routes";

export function signOutTarget(webBase: string): {
  basePath: string;
  signInHref: string;
} {
  const base = webBase.replace(/\/+$/u, "");
  return {
    basePath: new URL(base).pathname.replace(/\/+$/u, ""),
    signInHref: base + routePath("sign_in"),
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
    channel.postMessage("signed_out");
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
      if (event.data === "signed_out") handle();
    };
    channel.addEventListener("message", onMessage);
    return () => {
      channel.removeEventListener("message", onMessage);
      channel.close();
    };
  }, [basePath]);
}

export function useSignOutRedirect(
  basePath: string,
  signInHref: string,
): boolean {
  const [signedOut, setSignedOut] = useState(false);
  useSignOutListener(basePath, () => {
    flushSync(() => {
      setSignedOut(true);
    });
    window.location.replace(signInHref);
  });
  return signedOut;
}
