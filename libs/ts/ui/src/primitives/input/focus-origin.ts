"use client";

import { isFocusFromKeyboard, sourceOf } from "@ui-sdk/core";
import type { HTMLAttributes } from "react";

export const focusOriginProps: Pick<
  HTMLAttributes<HTMLElement>,
  "onFocusCapture" | "onPointerDownCapture" | "onKeyDownCapture"
> = {
  onFocusCapture(event) {
    event.currentTarget.dataset.focusOrigin =
      isFocusFromKeyboard() || sourceOf() === "keyboard"
        ? "keyboard"
        : "pointer";
  },
  onKeyDownCapture(event) {
    event.currentTarget.dataset.focusOrigin = "keyboard";
  },
  onPointerDownCapture(event) {
    event.currentTarget.dataset.focusOrigin = "pointer";
  },
};
