"use client";

import { useEffectEvent, useLayoutEffect, useState } from "react";
import { flushSync } from "react-dom";

export function watchReadReturn(hide: () => void, resume: () => void) {
  const restore = (event: PageTransitionEvent) => {
    if (event.persisted) resume();
  };
  const visibility = () => {
    if (document.visibilityState === "hidden") hide();
    else resume();
  };
  window.addEventListener("popstate", resume);
  window.addEventListener("pagehide", hide);
  window.addEventListener("pageshow", restore);
  document.addEventListener("visibilitychange", visibility);
  return () => {
    window.removeEventListener("popstate", resume);
    window.removeEventListener("pagehide", hide);
    window.removeEventListener("pageshow", restore);
    document.removeEventListener("visibilitychange", visibility);
  };
}

const keepResult = Symbol("keep");

export function useFreshRead<T>(
  key: string | undefined,
  revision: unknown,
  read: (signal: AbortSignal) => Promise<T>,
  keepOnError?: (error: unknown) => boolean,
): T | null | undefined {
  const [stored, setStored] = useState<{
    key: string;
    value: T | null;
  }>();
  const run = useEffectEvent(read);
  const shouldKeep = useEffectEvent((error: unknown) =>
    keepOnError ? keepOnError(error) : false,
  );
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
        .catch((error: unknown) =>
          !request.signal.aborted && shouldKeep(error) ? keepResult : null,
        )
        .then((value) => {
          if (request.signal.aborted) return;
          if (value === keepResult)
            setStored((current) =>
              current?.key === key && current.value !== null
                ? current
                : { key, value: null },
            );
          else setStored({ key, value });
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
    const unwatch = watchReadReturn(hide, resume);
    return () => {
      stop();
      unwatch();
    };
  }, [key, revision]);
  return stored?.key === key ? stored?.value : undefined;
}
