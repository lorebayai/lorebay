"use client";

import type { ChangeDetails } from "@ui-sdk/core";
import { useState } from "react";

type SheetMotionOptions<Details extends ChangeDetails> = {
  open?: boolean;
  onOpenChange?: (open: boolean, details: Details) => void;
  onOpenChangeComplete?: (open: boolean) => void;
};

type Transition = { open: boolean; fade: boolean };

export const defaultSheetMotion = { byKeyboard: false, fade: false };

export function prefersReducedMotion() {
  return (
    document.documentElement.dataset.motion === "reduce" ||
    window.matchMedia("(prefers-reduced-motion: reduce)").matches
  );
}

export function useSheetMotion<Details extends ChangeDetails>({
  open,
  onOpenChange,
  onOpenChangeComplete,
}: SheetMotionOptions<Details>) {
  const [byKeyboard, setByKeyboard] = useState(false);
  const [previousOpen, setPreviousOpen] = useState(open);
  const [request, setRequest] = useState<Transition>();
  const [transition, setTransition] = useState<Transition>();

  if (previousOpen !== open) {
    setPreviousOpen(open);
    setRequest(undefined);
    const acceptedRequest = request?.open === open ? request : undefined;
    setTransition(
      open === undefined
        ? undefined
        : (acceptedRequest ?? {
            open,
            fade: prefersReducedMotion(),
          }),
    );
  }
  return {
    motion: { byKeyboard, fade: transition?.fade ?? false },
    handleOpenChange: (nextOpen: boolean, details: Details) => {
      onOpenChange?.(nextOpen, details);
      if (details.canceled) return;
      // ui-sdk reports a resting mouse's hover as a virtual pointer.
      const keyboard =
        details.reason !== "trigger-hover" &&
        (details.source === "keyboard" || details.source === "virtual");
      setByKeyboard(keyboard);
      const next = {
        open: nextOpen,
        fade: details.reason !== "swipe" && prefersReducedMotion(),
      };
      if (open === undefined) setTransition(next);
      else setRequest(next);
    },
    handleOpenChangeComplete: (nextOpen: boolean) => {
      setTransition((current) =>
        current?.open === nextOpen ? undefined : current,
      );
      onOpenChangeComplete?.(nextOpen);
    },
  };
}
