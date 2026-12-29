"use client";

import { useEffectEvent, useLayoutEffect, useState } from "react";
import { flushSync } from "react-dom";

export function watchReadReturn(
  hide: () => void,
  resume: () => void,
  onPop: () => void = resume,
) {
  const restore = (event: PageTransitionEvent) => {
    if (event.persisted) resume();
  };
  const visibility = () => {
    if (document.visibilityState === "hidden") hide();
    else resume();
  };
  window.addEventListener("popstate", onPop);
  window.addEventListener("pagehide", hide);
  window.addEventListener("pageshow", restore);
  document.addEventListener("visibilitychange", visibility);
  return () => {
    window.removeEventListener("popstate", onPop);
    window.removeEventListener("pagehide", hide);
    window.removeEventListener("pageshow", restore);
    document.removeEventListener("visibilitychange", visibility);
  };
}

export function useFreshRead<T>(
  key: string | undefined,
  revision: unknown,
  read: (signal: AbortSignal) => Promise<T>,
  options?: { readonly keepOnPop?: boolean },
): T | null | undefined {
  const [stored, setStored] = useState<{
    key: string;
    value: T | null;
  }>();
  const run = useEffectEvent(read);
  const keepOnPop = options?.keepOnPop === true;
  useLayoutEffect(() => {
    // eslint-disable-next-line react-hooks/set-state-in-effect -- Restored Activity state must clear before paint.
    setStored(undefined);
  }, []);
  useLayoutEffect(() => {
    // eslint-disable-next-line react-hooks/set-state-in-effect -- Key changes and failed-read retries must clear before paint.
    setStored((stored) =>
      stored?.key === key && stored?.value !== null ? stored : undefined,
    );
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
          if (!request.signal.aborted) setStored({ key, value });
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
    start();
    const unwatch = watchReadReturn(hide, resume, keepOnPop ? start : resume);
    return () => {
      stop();
      unwatch();
    };
  }, [key, revision, keepOnPop]);
  return stored?.key === key ? stored?.value : undefined;
}
