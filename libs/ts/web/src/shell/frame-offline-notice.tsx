"use client";

import { useContext, type ReactNode } from "react";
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

/** For a view drawn within a page that already has the frame's notice. */
export function WithoutFrameOfflineNotice({
  children,
}: {
  children: ReactNode;
}) {
  return <FrameOfflineRetry value={null}>{children}</FrameOfflineRetry>;
}
