import { Button } from "@lorebay/ui/button";
import { EmptyState } from "@lorebay/ui/empty-state";
import { Notice } from "@lorebay/ui/notice";
import type { ReactNode } from "react";
import css from "./state-view.module.css";

export function PageListState({
  title,
  line,
  action,
  actionContent,
  pose = "empty",
}: {
  title: string;
  line: ReactNode;
  action?: { label: ReactNode } & ({ onClick: () => void } | { href: string });
  actionContent?: ReactNode;
  pose?: "empty" | "error";
}) {
  return (
    <EmptyState
      role={pose === "error" ? "alert" : undefined}
      reason="seal"
      sealPose={pose}
      title={title}
      description={line}
      action={
        actionContent ??
        (action && (
          <Button
            variant="primary"
            size="lg"
            render={"href" in action ? <a href={action.href} /> : undefined}
            onClick={"onClick" in action ? action.onClick : undefined}
          >
            {action.label}
          </Button>
        ))
      }
    />
  );
}

export function OfflineNotice({
  onRetry = () => {
    window.location.reload();
  },
  children = "You’re offline. Your last view is shown here.",
}: {
  onRetry?: () => void;
  children?: ReactNode;
}) {
  return (
    <div className={css.offline}>
      <Notice tone="warning" role="status">
        {children}
      </Notice>
      <Button
        className={css.offlineRetry}
        variant="secondary"
        size="sm"
        onClick={onRetry}
      >
        Try again
      </Button>
    </div>
  );
}

export function NoListMatches({
  onClear,
  message = "No matches",
}: {
  onClear: () => void;
  message?: string;
}) {
  return (
    <div className={css.noMatches}>
      <span role="status">{message}</span>
      <Button variant="ghost" size="sm" className={css.clear} onClick={onClear}>
        Clear
      </Button>
    </div>
  );
}
