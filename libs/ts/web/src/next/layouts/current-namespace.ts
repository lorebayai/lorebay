"use client";

import { createContext, useContext, useLayoutEffect } from "react";
import type {
  LiveOutlinePage,
  useLiveOutline,
} from "../../live/use-live-outline";

export const CurrentNamespace = createContext<
  ((id: string) => (() => void) | undefined) | null
>(null);

export const CurrentLiveView = createContext<{
  draw: (page: LiveOutlinePage) => () => void;
  reader: string;
  endingSession: boolean;
  page: LiveOutlinePage | undefined;
  outline: ReturnType<typeof useLiveOutline>;
} | null>(null);

export function DrawnNamespace({
  id,
  address,
}: {
  id: string;
  address: string;
}) {
  const draw = useContext(CurrentNamespace);
  useLayoutEffect(() => draw?.(id), [draw, id, address]);
  return null;
}
