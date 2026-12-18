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
