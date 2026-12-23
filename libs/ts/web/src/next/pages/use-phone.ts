"use client";

import { useSyncExternalStore } from "react";

const phoneMedia = "(width <= 760px)";

function subscribePhone(notify: () => void) {
  const media = matchMedia(phoneMedia);
  media.addEventListener("change", notify);
  return () => {
    media.removeEventListener("change", notify);
  };
}

export function usePhone(): boolean {
  return useSyncExternalStore(
    subscribePhone,
    () => matchMedia(phoneMedia).matches,
    () => false,
  );
}

/** Unlike `usePhone`, says when the device isn't known yet. */
export function useDevice(): "pending" | "phone" | "desktop" {
  return useSyncExternalStore(
    subscribePhone,
    () => (matchMedia(phoneMedia).matches ? "phone" : "desktop"),
    () => "pending",
  );
}
