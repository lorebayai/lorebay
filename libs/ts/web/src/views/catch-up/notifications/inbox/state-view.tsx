import { Button } from "@lorebay/ui/button";
import { Skeleton } from "@lorebay/ui/skeleton";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import type { Request } from "../../../spaces/requests/request";
import css from "./inbox-view.module.css";

export function LoadingRows({ rows }: { rows: readonly Request[] }) {
  return (
    <div className={css.index} role="status" aria-busy="true">
      <VisuallyHidden>Loading the Inbox…</VisuallyHidden>
      {[true, false].map((blocking) => (
        <div className={css.group} key={String(blocking)}>
          <h2 aria-hidden="true">
            <Skeleton className={css.loadingMeta} />
          </h2>
          {rows
            .filter((row) => Boolean(row.blocking) === blocking)
            .map((row) => (
              <div key={row.id} className={css.loadingRow} aria-hidden="true">
                <Skeleton shape="block" className={css.loadingMark} />
                <div className={css.indexInside}>
                  <Skeleton className={css.loadingMeta} />
                  <Skeleton render={<strong />} className={css.loadingTitle}>
                    {row.changes
                      ? `${String(row.changes.length)} changes · 0 of ${String(row.changes.length)} viewed`
                      : `“${row.question}”`}
                  </Skeleton>
                  <Skeleton className={css.loadingQuiet} />
                </div>
              </div>
            ))}
        </div>
      ))}
    </div>
  );
}

export function LoadingActivity() {
  return (
    <div role="status" aria-busy="true">
      <VisuallyHidden>Loading older updates…</VisuallyHidden>
      {[0, 1, 2].map((index) => (
        <div key={index} className={css.activityRow} aria-hidden="true">
          <Skeleton
            shape="circle"
            className={[css.loadingDot, css.activityDot]
              .filter(Boolean)
              .join(" ")}
          />
          <Skeleton
            shape="block"
            className={[css.loadingMark, css.activityMark]
              .filter(Boolean)
              .join(" ")}
          />
          <Skeleton
            className={[css.loadingMain, css.activitySentence]
              .filter(Boolean)
              .join(" ")}
          />
          <Skeleton
            className={[css.loadingTime, css.activityWhen]
              .filter(Boolean)
              .join(" ")}
          />
          <div className={css.activityContext}>
            <Skeleton className={css.loadingQuiet} />
          </div>
        </div>
      ))}
    </div>
  );
}

export function LoadingPane() {
  return (
    <div
      className={[css.pane, css.loadingPane].filter(Boolean).join(" ")}
      aria-hidden="true"
    >
      <div className={css.paneCard}>
        <div className={css.paneBody}>
          <Skeleton className={css.loadingMeta} />
          <Skeleton className={css.loadingQuiet} />
          <Skeleton className={css.loadingMeta} />
          <Skeleton className={css.loadingQuestion} />
          <Skeleton className={css.loadingQuiet} />
        </div>
        <div
          className={[css.decisionFoot, css.loadingActions]
            .filter(Boolean)
            .join(" ")}
        >
          {[0, 1, 2].map((index) => (
            <Skeleton key={index} shape="block" />
          ))}
        </div>
      </div>
    </div>
  );
}

export function Retry({
  run,
  label = "Try again",
  className,
}: {
  run: () => void;
  label?: string;
  className?: string;
}) {
  return (
    <Button size="sm" className={className} onClick={run}>
      {label}
    </Button>
  );
}
