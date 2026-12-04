"use client";

import { Fragment, useLayoutEffect, useState, type ReactNode } from "react";

export type OverlayLifecycle = {
  open: boolean;
  onOpenChangeComplete: (open: boolean) => void;
};

export function OverlayPresence<Selection>({
  selection,
  selectionKey,
  children,
}: {
  selection?: Selection;
  selectionKey?: string;
  children: (shown: Selection, lifecycle: OverlayLifecycle) => ReactNode;
}) {
  const [state, setState] = useState<{
    selection?: Selection;
    selectionKey?: string;
    shown?: Selection;
    shownKey?: string;
    phase: "closed" | "opening" | "open" | "closing";
  }>({
    selection,
    selectionKey,
    shown: selection,
    shownKey: selectionKey,
    phase: selection === undefined ? "closed" : "open",
  });
  if (state.selection !== selection || state.selectionKey !== selectionKey) {
    const next = { ...state, selection, selectionKey };
    if (state.phase === "closed" || state.phase === "opening") {
      setState({
        ...next,
        shown: selection,
        shownKey: selectionKey,
        phase: selection === undefined ? "closed" : "opening",
      });
    } else if (selection === undefined || state.shownKey !== selectionKey) {
      setState({ ...next, phase: "closing" });
    } else {
      setState({ ...next, shown: selection, phase: "open" });
    }
  }

  useLayoutEffect(() => {
    if (state.phase !== "opening") return;
    // eslint-disable-next-line react-hooks/set-state-in-effect -- The surface needs a committed closed root to animate entry.
    setState((current) => ({ ...current, phase: "open" }));
  }, [state.phase]);

  if (state.shown === undefined) return null;
  // Each keyed payload gets its own subtree, so no state crosses a replacement.
  return (
    <Fragment key={state.shownKey}>
      {children(state.shown, {
        open: state.phase === "open",
        onOpenChangeComplete: (open) => {
          if (open || state.phase !== "closing") return;
          setState((current) => {
            if (current.phase !== "closing" || current.shown !== state.shown)
              return current;
            return {
              ...current,
              shown: current.selection,
              shownKey: current.selectionKey,
              phase: current.selection === undefined ? "closed" : "opening",
            };
          });
        },
      })}
    </Fragment>
  );
}
