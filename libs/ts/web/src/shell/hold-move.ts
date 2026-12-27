"use client";

import { createContext } from "react";

export type LeaveGuard = (href: string, proceed: () => void) => boolean;

/** Acquires a hold on address-move reloads until the returned function runs. */
export const HoldMove = createContext<() => () => void>(() => () => {});

/** Registers a guard that can pause in-app navigation to confirm discarding unsaved work. */
export const RegisterLeaveGuard = createContext<
  (guard: LeaveGuard) => () => void
>(() => () => {});
