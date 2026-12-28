"use client";

import { useCallback, useRef, useState } from "react";
import { flushSync } from "react-dom";

import { sessionRevision } from "../live/session-revision";

type SessionHold = false | "draft" | "checking";

export function useDraftSession(hasDraft?: () => boolean) {
  const current = useRef<{ generation: number; held: SessionHold }>({
    generation: 0,
    held: false,
  });
  const [held, setHeld] = useState<SessionHold>(false);
  const hold = useCallback(
    (checking = false) => {
      const state = current.current;
      state.generation++;
      if (state.held === "draft") return true;
      const next = hasDraft?.() ? "draft" : checking ? "checking" : false;
      if (!next) return false;
      if (state.held !== next) {
        state.held = next;
        flushSync(() => {
          setHeld(next);
        });
      }
      return true;
    },
    [hasDraft],
  );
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
