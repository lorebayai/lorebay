"use client";

import { useEffectEvent, useLayoutEffect, useState } from "react";
import { flushSync } from "react-dom";

export function useFreshRead<T>(
  key: string | undefined,
  revision: unknown,
  read: (signal: AbortSignal) => Promise<T>,
): T | null | undefined {
  const [stored, setStored] = useState<{
    key: string;
    revision: unknown;
    value: T | null;
  }>();
  const run = useEffectEvent(read);
  useLayoutEffect(() => {
    // eslint-disable-next-line react-hooks/set-state-in-effect -- Restored Activity state must clear before paint.
    setStored(undefined);
    if (key === undefined) return;
    let active: AbortController | undefined;
    const stop = () => {
      active?.abort();
    };
    const start = () => {
      stop();
      if (document.visibilityState === "hidden") return;
      const request = new AbortController();
      active = request;
      void run(request.signal)
        .catch(() => null)
        .then((value) => {
          if (!request.signal.aborted) setStored({ key, revision, value });
        });
    };
    const hide = () => {
      stop();
      flushSync(() => {
        setStored(undefined);
      });
    };
    const resume = () => {
      hide();
      start();
    };
    const restore = (event: PageTransitionEvent) => {
      if (event.persisted) resume();
    };
    start();
    window.addEventListener("popstate", resume);
    window.addEventListener("pagehide", hide);
    window.addEventListener("pageshow", restore);
    document.addEventListener("visibilitychange", resume);
    return () => {
      stop();
      window.removeEventListener("popstate", resume);
      window.removeEventListener("pagehide", hide);
      window.removeEventListener("pageshow", restore);
      document.removeEventListener("visibilitychange", resume);
    };
  }, [key, revision]);
  return stored?.key === key && stored?.revision === revision
    ? stored?.value
    : undefined;
}
