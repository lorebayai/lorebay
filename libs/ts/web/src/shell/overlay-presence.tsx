"use client";

import { Fragment, useLayoutEffect, useState, type ReactNode } from "react";

export type OverlayLifecycle = {
  open: boolean;
  onOpenChangeComplete: (open: boolean) => void;
};

export function OverlayPresence<Selection>({
  selection,
  selectionKey,
  canShow,
  children,
}: {
  selection?: Selection;
  selectionKey?: string;
  canShow?: (selection: Selection) => boolean;
  children: (shown: Selection, lifecycle: OverlayLifecycle) => ReactNode;
}) {
  const wanted =
    selection !== undefined && canShow?.(selection) === false
      ? undefined
      : selection;
  const wantedKey = wanted === selection ? selectionKey : undefined;
  const [state, setState] = useState<{
    selection?: Selection;
    selectionKey?: string;
    shown?: Selection;
    shownKey?: string;
    phase: "closed" | "opening" | "open" | "closing";
  }>({
    selection: wanted,
    selectionKey: wantedKey,
    shown: wanted,
    shownKey: wantedKey,
    phase: wanted === undefined ? "closed" : "open",
  });
  const invalidShown =
    state.shown !== undefined && canShow?.(state.shown) === false;
  if (
    invalidShown ||
    state.selection !== wanted ||
    state.selectionKey !== wantedKey
  ) {
    const next = { ...state, selection: wanted, selectionKey: wantedKey };
    if (invalidShown || state.phase === "closed" || state.phase === "opening") {
      setState({
        ...next,
        shown: wanted,
        shownKey: wantedKey,
        phase: wanted === undefined ? "closed" : "opening",
      });
    } else if (wanted === undefined || state.shownKey !== wantedKey) {
      setState({ ...next, phase: "closing" });
    } else {
      setState({ ...next, shown: wanted, phase: "open" });
    }
  }

  useLayoutEffect(() => {
    if (state.phase !== "opening") return;
    // eslint-disable-next-line react-hooks/set-state-in-effect -- The surface needs a committed closed root to animate entry.
    setState((current) => ({ ...current, phase: "open" }));
  }, [state.phase]);

  if (invalidShown || state.shown === undefined) return null;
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
