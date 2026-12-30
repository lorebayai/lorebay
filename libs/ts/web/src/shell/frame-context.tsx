"use client";

import { createContext, useCallback, useContext, type ReactNode } from "react";
import type { AppFrameProps, SpaceSection } from "./app-frame";

/** The title the Settings frame draws over its page. */
export const SettingsHeading = createContext<string | undefined>(undefined);

/** Allows an in-shell page (such as an agent-only link notice) to suppress the space sidebar and phone space tabs. */
export const AgentNoticeShellContext = createContext<
  ((active: boolean) => void) | undefined
>(undefined);

export const FrameContext = createContext<
  | {
      frame: Omit<AppFrameProps, "children">;
      reader?: string;
      pageBanner?: ReactNode;
      path: string;
      navigate?: (href: string) => void | Promise<void>;
      scope: "person" | "namespace" | undefined;
      lastSpace?: { id: string; section?: SpaceSection };
      leave?: () => () => void;
      leaveSession?: () => () => void;
    }
  | undefined
>(undefined);

const noop = () => {};

/** Holds the frame's move while this page ends its namespace; call the returned function if the change fails or is refused. Outside a frame it does nothing. */
export function useFrameLeave(): () => () => void {
  const leave = useContext(FrameContext)?.leave;
  return useCallback(() => leave?.() ?? noop, [leave]);
}

/** Holds the frame's sign-out reload while this page deletes the account; call the returned function if the change fails or is refused. Outside a frame it does nothing. */
export function useFrameSessionLeave(): () => () => void {
  const leaveSession = useContext(FrameContext)?.leaveSession;
  return useCallback(() => leaveSession?.() ?? noop, [leaveSession]);
}
