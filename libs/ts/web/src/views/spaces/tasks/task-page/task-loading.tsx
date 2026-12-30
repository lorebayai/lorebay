import { useTranslations } from "#translator";
import { Skeleton } from "@lorebay/ui/skeleton";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import { useSyncExternalStore, type RefObject } from "react";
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
  page = false,
  decision = true,
  headingLevel = 1,
  pageRef,
}: {
  phone: boolean;
  tight?: boolean;
  /** Takes a full page's column, at the width of a task with a result. */
  page?: boolean;
  /** Reserves room for a decision card. */
  decision?: boolean;
  headingLevel?: 1 | 2;
  pageRef?: RefObject<HTMLElement | null>;
}) {
  const t = useTranslations();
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
      data-page-column={page ? "task-result" : undefined}
      data-server-markup={serverMarkup || undefined}
      data-phone-header-pending=""
      data-phone={phone || undefined}
      data-tight={tight || undefined}
      data-decision={decision || undefined}
    >
      <VisuallyHidden render={headingLevel === 1 ? <h1 /> : <h2 />}>
        {t("web.spaces.taskLoading.label")}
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
