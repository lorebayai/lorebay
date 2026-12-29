"use client";

import { useSyncExternalStore } from "react";
import type { PopoverProps } from "./popover";

function mediaPreference(query: string) {
  return {
    subscribe: (onChange: () => void) => {
      const media = window.matchMedia(query);
      media.addEventListener("change", onChange);
      return () => {
        media.removeEventListener("change", onChange);
      };
    },
    matches: () => window.matchMedia(query).matches,
  };
}

const phoneQuery = "(max-width: 640px)";
const questionPhoneQuery = "(max-width: 599px)";
// Match ui-sdk's automatic sheet breakpoint for the trigger's focus behavior.
const sheet = mediaPreference(`${phoneQuery} and (pointer: coarse)`);
const phone = mediaPreference(questionPhoneQuery);

function serverPreference() {
  return undefined;
}

export function useSheetPreference() {
  return useSyncExternalStore<boolean | undefined>(
    sheet.subscribe,
    sheet.matches,
    serverPreference,
  );
}

export function usePhonePreference() {
  return useSyncExternalStore<boolean | undefined>(
    phone.subscribe,
    phone.matches,
    serverPreference,
  );
}

export function useOpensAsSheet(presentation: PopoverProps["presentation"]) {
  const smallTouchScreen = useSheetPreference();
  return (
    presentation === "sheet" ||
    (presentation === "auto" && smallTouchScreen === true)
  );
}
