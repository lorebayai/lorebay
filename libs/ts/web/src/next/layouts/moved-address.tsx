"use client";

import { createContext, startTransition, useContext, useEffect } from "react";

const typedIn = new Set<EventTarget>();
function note({ target }: Event) {
  if (target) typedIn.add(target);
}
// Listens from the shell's first load, so it knows what was typed before a move is known.
if (typeof document !== "undefined") {
  document.addEventListener("input", note, true);
  // A paste handler may write into the field itself, with no `input` event.
  document.addEventListener("paste", note, true);
}

function holdsText(field: EventTarget) {
  if (!(field instanceof HTMLElement) || !field.isConnected) return false;
  if (field instanceof HTMLTextAreaElement) return field.value !== "";
  if (field instanceof HTMLInputElement)
    return !["checkbox", "radio"].includes(field.type) && field.value !== "";
  return field.isContentEditable && field.textContent !== "";
}

export function hasTypedText(): boolean {
  for (const field of typedIn) {
    if (field instanceof Node && !field.isConnected) typedIn.delete(field);
    else if (
      !(
        field instanceof HTMLInputElement &&
        (["password", "search"].includes(field.type) ||
          ["current-password", "new-password", "one-time-code"].includes(
            field.autocomplete,
          ))
      ) &&
      holdsText(field)
    )
      return true;
  }
  return false;
}

export function forgetTypedText() {
  typedIn.clear();
}

/** True while an address move is held, such as during navigation or an unsaved draft. */
export const MoveHeld = createContext(false);

/** Acquires a hold on address-move reloads until the returned function runs. */
export {
  HoldMove,
  RegisterLeaveGuard,
  WatchLiveSpace,
} from "../../shell/hold-move";

/** Starts a navigation that holds the move until React has drawn or dropped it. */
export const StartMove = createContext(startTransition);

/** Loads a page whose address has changed again, once no field holds typed text. */
export function MovedAddress({ moved }: { moved: boolean }) {
  const held = useContext(MoveHeld);
  useEffect(() => {
    // A reload, so the server redirects whichever page the tab is on by now.
    if (moved && !held && ![...typedIn].some(holdsText))
      window.location.reload();
  });
  return null;
}
