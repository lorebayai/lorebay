import { PageHeader } from "@lorebay/ui/page-header";
import { Skeleton } from "@lorebay/ui/skeleton";
import { CardGrid, CardGridItem } from "@lorebay/ui/widget-grid";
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
      <div role="status" aria-busy="true">
        <VisuallyHidden>{loadingLabel}</VisuallyHidden>
        <CardGrid count={4}>
          {["waiting", "goals", "agents", "results"].map((kind) => (
            <CardGridItem key={kind} className={css.skeletonCard}>
              <Skeleton className={css.skeletonHeading} />
              <Skeleton className={css.skeletonRow} />
            </CardGridItem>
          ))}
        </CardGrid>
      </div>
    </div>
  );
}
