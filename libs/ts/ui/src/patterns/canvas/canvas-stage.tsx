"use client";

import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import type { RefCallback } from "react";

export type CanvasStageProps = PartProps<"div"> & {
  stageRef: RefCallback<HTMLDivElement>;
  worldRef: RefCallback<HTMLDivElement>;
  worldClassName?: string;
};

export function CanvasStage({
  stageRef,
  worldRef,
  worldClassName,
  children,
  render,
  ...props
}: CanvasStageProps) {
  return renderElement(
    "div",
    mergeProps(
      {
        tabIndex: 0,
        ref: stageRef,
        children: (
          <div className={worldClassName} data-camera-world="" ref={worldRef}>
            {typeof children === "function" ? children({}) : children}
          </div>
        ),
      },
      props,
    ),
    render,
  );
}
