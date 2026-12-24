"use client";

import { useEffect } from "react";

const typedIn = new Set<EventTarget>();
// Listens from the shell's first load, so it knows what was typed before a move is known.
if (typeof document !== "undefined")
  document.addEventListener(
    "input",
    ({ target }) => {
      if (target) typedIn.add(target);
    },
    true,
  );

function holdsText(field: EventTarget) {
  if (!(field instanceof HTMLElement) || !field.isConnected) return false;
  if (field instanceof HTMLTextAreaElement) return field.value !== "";
  if (field instanceof HTMLInputElement)
    return !["checkbox", "radio"].includes(field.type) && field.value !== "";
  return field.isContentEditable && field.textContent !== "";
}

/** Loads a page whose address has changed again, once no field holds typed text. */
export function MovedAddress({ moved }: { moved: boolean }) {
  useEffect(() => {
    // A reload, so the server redirects whichever page the tab is on by now.
    if (moved && ![...typedIn].some(holdsText)) window.location.reload();
  });
  return null;
}
