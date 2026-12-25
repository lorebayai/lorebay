import { PageHeader } from "@lorebay/ui/page-header";
import { Skeleton } from "@lorebay/ui/skeleton";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";

import css from "./home-page-view.module.css";

/** Home before its widgets are read. */
export function HomeLoading({
  title,
  loadingLabel,
}: {
  title: string;
  loadingLabel: string;
}) {
  return (
    <div className={css.page}>
      <PageHeader title={title} />
      <div role="status" aria-busy="true" className={css.stack}>
        <VisuallyHidden>{loadingLabel}</VisuallyHidden>
        {["M", "M", "S"].map((size, index) => (
          <div
            key={index}
            className={css.skeletonCard}
            data-size={size}
            aria-hidden="true"
          >
            <Skeleton className={css.skeletonHeading} />
            <Skeleton className={css.skeletonRow} />
          </div>
        ))}
      </div>
    </div>
  );
}
