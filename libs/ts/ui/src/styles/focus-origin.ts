"use client";

import type { HTMLAttributes } from "react";

export const nativeFocusOriginProps: Pick<
  HTMLAttributes<HTMLElement>,
  "onFocusCapture" | "onPointerDownCapture" | "onKeyDownCapture"
> = {
  onFocusCapture(event) {
    event.currentTarget.dataset.focusOrigin = event.currentTarget.matches(
      ":focus-visible",
    )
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
