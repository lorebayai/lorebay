"use client";

import { createContext, useContext, useLayoutEffect } from "react";
import type { LiveHint } from "../../live/live-stream";
import type {
  LiveOutlinePage,
  useLiveOutline,
} from "../../live/use-live-outline";
import type { HintKind } from "../../routes";
import type { FrameSpace } from "../../shell/app-frame";

export const CurrentNamespace = createContext<
  ((id: string) => (() => void) | undefined) | null
>(null);

export const CurrentSpace = createContext<
  ((namespace: string, space: FrameSpace) => () => void) | null
>(null);

export const CurrentLiveView = createContext<{
  draw: (page: LiveOutlinePage) => () => void;
  reader: string;
  endingSession: boolean;
  page: LiveOutlinePage | undefined;
  outline: ReturnType<typeof useLiveOutline>;
} | null>(null);

export type PageHint = { kind: HintKind; scopes: LiveHint["scopes"] };

export type PageHintListener = {
  /** Rereads affected sources and reports whether the server page needs a refresh. */
  onHint: (hint: PageHint) => boolean;
  onResync: () => void;
};

export const CurrentPageHints = createContext<
  ((listener: PageHintListener) => () => void) | null
>(null);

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

export function DrawnSpace({
  namespace,
  space,
}: {
  namespace: string;
  space: FrameSpace;
}) {
  const draw = useContext(CurrentSpace);
  useLayoutEffect(() => draw?.(namespace, space), [draw, namespace, space]);
  return null;
}
