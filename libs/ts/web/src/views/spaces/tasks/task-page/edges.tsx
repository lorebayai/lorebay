import { AddressStateView } from "../../../../shell/not-found/address-state-view";
import { OfflineNotice } from "../../../../shell/state-view";
import { CapabilityLine } from "@lorebay/ui/capability-line";
import { Skeleton } from "@lorebay/ui/skeleton";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import { useSyncExternalStore, type RefObject } from "react";
import type { TaskView } from "./use-task";
import css from "./edges.module.css";
import pageCss from "./page.module.css";

function subscribeHydration() {
  return () => {};
}

/** True for the markup the server drew, until the page hydrates. */
export function useServerMarkup() {
  return useSyncExternalStore(
    subscribeHydration,
    () => false,
    () => true,
  );
}

export function LoadingTask({
  phone,
  tight = false,
  decision = true,
  headingLevel = 1,
  pageRef,
}: {
  phone: boolean;
  tight?: boolean;
  /** Reserves room for a decision card. */
  decision?: boolean;
  headingLevel?: 1 | 2;
  pageRef?: RefObject<HTMLElement | null>;
}) {
  const serverMarkup = useServerMarkup();
  return (
    <div
      ref={(element) => {
        if (pageRef) pageRef.current = element;
      }}
      role="status"
      aria-busy="true"
      tabIndex={0}
      className={[pageCss.page, css.loading].join(" ")}
      data-wide=""
      data-server-markup={serverMarkup || undefined}
      data-phone-header-pending=""
      data-phone={phone || undefined}
      data-tight={tight || undefined}
      data-decision={decision || undefined}
    >
      <VisuallyHidden render={headingLevel === 1 ? <h1 /> : <h2 />}>
        Loading the task…
      </VisuallyHidden>
      <div className={pageCss.header} aria-hidden="true">
        <div className={css.loadingHeading}>
          <Skeleton className={css.loadingTitle} />
          {phone && <Skeleton className={css.loadingTitle} />}
        </div>
        <div className={css.loadingStatus}>
          <Skeleton className={css.loadingPill} />
          <Skeleton className={css.loadingLine} />
        </div>
      </div>
      <div
        className={[pageCss.main, css.loadingMain].join(" ")}
        aria-hidden="true"
      >
        <div className={css.loadingTabs}>
          {(decision ? [1, 2, 3, 4] : [1, 2]).map((tab) => (
            <Skeleton key={tab} />
          ))}
        </div>
        <div className={css.loadingReader}>
          <div className={css.loadingToolbar}>
            <Skeleton className={css.loadingFile} />
            <Skeleton className={css.loadingModes} />
          </div>
          <div className={css.loadingPaper}>
            <Skeleton className={css.loadingPassage} />
            <Skeleton />
            <Skeleton />
            <Skeleton className={css.loadingLine} />
            <Skeleton className={css.loadingPassage} />
            <Skeleton />
            <Skeleton className={css.loadingLine} />
          </div>
        </div>
      </div>
      <div
        className={[pageCss.side, css.loadingRail].join(" ")}
        aria-hidden="true"
      >
        {decision && (
          <div className={css.loadingDecision}>
            <div className={css.loadingDecisionText}>
              <Skeleton className={css.loadingLine} />
              <Skeleton />
            </div>
            <Skeleton className={css.loadingAction} />
          </div>
        )}
        <div className={css.loadingFacts}>
          {(decision ? [1, 2, 3, 4] : [1, 2]).map((row) => (
            <div key={row}>
              <Skeleton className={css.loadingPill} />
              <Skeleton className={css.loadingLine} />
            </div>
          ))}
        </div>
      </div>
    </div>
  );
}

export function MissingTask({ view }: { view: TaskView }) {
  return (
    <AddressStateView
      state={view.availability === "no-access" ? "no-access" : "unknown"}
      phone={view.phone}
      backLabel="Back to Spaces"
      onBack={
        view.onBack ??
        (view.backHref
          ? () => {
              view.navigate(view.backHref ?? "");
            }
          : undefined)
      }
    />
  );
}

export function TaskAvailability({
  offline,
  retry,
}: {
  offline: boolean;
  retry: () => void;
}) {
  if (offline)
    return (
      <OfflineNotice onRetry={retry}>
        You’re offline. This is the last saved copy.
      </OfflineNotice>
    );
  return (
    <CapabilityLine cause="read-only">
      This space is read-only. You can still read the task.
    </CapabilityLine>
  );
}
