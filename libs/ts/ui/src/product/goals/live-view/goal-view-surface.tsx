"use client";

import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import css from "./goal-view-surface.module.css";

export function GoalViewSurface({ render, ...props }: PartProps<"div">) {
  return renderElement(
    "div",
    mergeProps({ className: css.page }, props),
    render,
  );
}

export function GoalAvailability({ render, ...props }: PartProps<"p">) {
  return renderElement(
    "p",
    mergeProps({ className: css.availability, role: "status" }, props),
    render,
  );
}
