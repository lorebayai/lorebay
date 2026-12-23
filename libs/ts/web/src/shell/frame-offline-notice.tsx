"use client";

import { useContext } from "react";
import { FrameOfflineRetry } from "./offline-retry";
import { OfflineNotice } from "./state-view";
import css from "./state-view.module.css";

/** The frame's offline notice, drawn under a page's title so the frame draws none above it. */
export function FrameOfflineNotice() {
  const onRetry = useContext(FrameOfflineRetry);
  return (
    onRetry && (
      <div className={css.belowTitle}>
        <OfflineNotice onRetry={onRetry} />
      </div>
    )
  );
}
