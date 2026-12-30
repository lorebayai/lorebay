"use client";

import { useSyncExternalStore } from "react";

const phoneMedia = "(width <= 760px)";

function subscribeMedia(query: string, notify: () => void) {
  const media = matchMedia(query);
  media.addEventListener("change", notify);
  return () => {
    media.removeEventListener("change", notify);
  };
}

export function usePhone(query = phoneMedia): boolean {
  return useSyncExternalStore(
    (notify) => subscribeMedia(query, notify),
    () => matchMedia(query).matches,
    () => false,
  );
}

/** Unlike `usePhone`, says when the device isn't known yet. */
export function useDevice(): "pending" | "phone" | "desktop" {
  return useSyncExternalStore(
    (notify) => subscribeMedia(phoneMedia, notify),
    () => (matchMedia(phoneMedia).matches ? "phone" : "desktop"),
    () => "pending",
  );
}
