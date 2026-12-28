"use client";

import { createContext, startTransition, useContext, useEffect } from "react";

import { hasMoveText } from "../../shell/typed-text";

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
    if (moved && !held && !hasMoveText()) window.location.reload();
  });
  return null;
}
