"use client";

import type { ConfirmDialogProps } from "@lorebay/ui/confirm-dialog";
import { useLayoutEffect, useState, type ReactNode } from "react";

export type ConfirmationPresence = {
  open: boolean;
  onOpenChangeComplete: (open: boolean) => void;
};

export function fadesConfirmation(
  presentation: ConfirmDialogProps["presentation"],
) {
  if (typeof window === "undefined" || presentation === "dialog") return false;
  const sheet =
    presentation === "sheet" ||
    window.matchMedia("(max-width: 640px) and (pointer: coarse)").matches;
  return (
    sheet &&
    (document.documentElement.dataset.motion === "reduce" ||
      window.matchMedia("(prefers-reduced-motion: reduce)").matches)
  );
}

export function ConfirmDialogPresence<T>({
  selection,
  presentation,
  waitForExitOnReplacement,
  children,
}: {
  selection?: T;
  presentation:
    | ConfirmDialogProps["presentation"]
    | ((selection: T) => ConfirmDialogProps["presentation"]);
  waitForExitOnReplacement?: (current: T, next: T) => boolean;
  children: (selection: T, presence: ConfirmationPresence) => ReactNode;
}) {
  const [state, setState] = useState<{
    selection?: T;
    shown?: T;
    opening: boolean;
    exit?: { kind: "dismissal" | "replacement" };
  }>({
    selection,
    shown: selection,
    opening: false,
  });
  const fades = (current: T) =>
    fadesConfirmation(
      typeof presentation === "function" ? presentation(current) : presentation,
    );
  if (state.selection !== selection) {
    if (state.exit?.kind === "replacement") {
      setState({ ...state, selection });
    } else if (selection !== undefined) {
      const replace =
        !state.opening &&
        state.selection !== undefined &&
        state.shown !== undefined &&
        waitForExitOnReplacement?.(state.shown, selection) &&
        fades(state.shown);
      setState({
        selection,
        shown: replace ? state.shown : selection,
        opening:
          !replace &&
          (state.opening || (state.shown === undefined && fades(selection))),
        exit: replace ? { kind: "replacement" } : undefined,
      });
    } else {
      const retain =
        !state.opening && state.shown !== undefined && fades(state.shown);
      setState({
        selection,
        shown: retain ? state.shown : undefined,
        opening: false,
        exit: retain ? { kind: "dismissal" } : undefined,
      });
    }
  }

  useLayoutEffect(() => {
    // eslint-disable-next-line react-hooks/set-state-in-effect -- The surface needs a committed closed root to animate entry.
    if (state.opening) setState((current) => ({ ...current, opening: false }));
  }, [state.opening]);

  if (state.shown === undefined) return null;
  return children(state.shown, {
    open: selection !== undefined && !state.opening && !state.exit,
    onOpenChangeComplete: (open) => {
      if (open || !state.exit) return;
      setState((current) => {
        if (current.exit !== state.exit) return current;
        const next = current.selection;
        return {
          selection: next,
          shown: next,
          opening: next !== undefined && fades(next),
        };
      });
    },
  });
}
