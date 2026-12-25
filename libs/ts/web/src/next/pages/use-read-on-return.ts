"use client";

import { useEffect } from "react";

/** The reader goes to their tool and comes back, so the page reads again on return. */
export function useReadOnReturn(watching: boolean, read: () => void) {
  useEffect(() => {
    if (!watching) return;
    const look = () => {
      if (document.visibilityState === "visible") read();
    };
    window.addEventListener("focus", look);
    document.addEventListener("visibilitychange", look);
    return () => {
      window.removeEventListener("focus", look);
      document.removeEventListener("visibilitychange", look);
    };
  }, [read, watching]);
}
