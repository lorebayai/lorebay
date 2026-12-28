"use client";

import { useCallback, useRef, useState } from "react";
import { flushSync } from "react-dom";

import { sessionRevision } from "../live/session-revision";

export function useDraftSession(hasDraft?: () => boolean) {
  const current = useRef({ generation: 0, held: false });
  const [held, setHeld] = useState(false);
  const hold = useCallback(() => {
    current.current.generation++;
    if (current.current.held) return true;
    if (!hasDraft?.()) return false;
    current.current.held = true;
    flushSync(() => {
      setHeld(true);
    });
    return true;
  }, [hasDraft]);
  const resume = useCallback(() => {
    current.current.held = false;
    setHeld(false);
  }, []);
  const checkpoint = useCallback(() => {
    const { generation, held } = current.current;
    const revision = sessionRevision();
    return {
      held,
      isCurrent: () =>
        generation === current.current.generation &&
        revision === sessionRevision(),
    };
  }, []);
  const readGuard = useCallback(() => {
    const { isCurrent } = checkpoint();
    return () => !current.current.held && isCurrent();
  }, [checkpoint]);
  return { current, held, hold, resume, readGuard, checkpoint };
}
