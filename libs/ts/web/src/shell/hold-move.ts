"use client";

import { createContext, useContext, useLayoutEffect } from "react";

export type LeaveGuard = (href: string, proceed: () => void) => boolean;

/** Acquires a hold on address-move reloads until the returned function runs. */
export const HoldMove = createContext<() => () => void>(() => () => {});

export const HoldDraft = createContext<() => () => void>(() => () => {});

export function useDraftMoveHold(dirty: boolean) {
  const holdMove = useContext(HoldMove);
  const holdDraft = useContext(HoldDraft);
  useLayoutEffect(() => {
    if (!dirty) return;
    const releaseMove = holdMove();
    const releaseDraft = holdDraft();
    return () => {
      releaseDraft();
      releaseMove();
    };
  }, [dirty, holdDraft, holdMove]);
}

/** Registers a guard that can pause in-app navigation to confirm discarding unsaved work. */
export const RegisterLeaveGuard = createContext<
  (guard: LeaveGuard) => () => void
>(() => () => {});

/** Marks a space ID as still readable by the mounted page so live updates continue while archived. */
export const WatchLiveSpace = createContext<(spaceId: string) => () => void>(
  () => () => {},
);
