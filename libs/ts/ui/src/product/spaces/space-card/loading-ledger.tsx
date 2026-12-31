import { Skeleton } from "../../../primitives/skeleton";
import { VisuallyHidden } from "../../../primitives/visually-hidden";
import css from "./space-ledger.module.css";

export function LoadingLedger({
  title,
  hideTitle,
  phone,
}: {
  title: string;
  hideTitle?: boolean;
  phone?: boolean;
}) {
  return (
    <div
      className={css.layout}
      data-phone={phone || undefined}
      aria-busy="true"
    >
      <section className={css.section} aria-label={title}>
        {hideTitle ? (
          <VisuallyHidden render={<h2 />}>{title}</VisuallyHidden>
        ) : (
          <h2 className={css.title}>{title}</h2>
        )}
        <div className={css.list} aria-hidden="true">
          {["first", "second", "third"].map((row) => (
            <div className={css.row} key={row}>
              <div className={css.main}>
                <Skeleton className={css.loadingTile} shape="block" />
                <Skeleton className={css.loadingName} />
              </div>
              <Skeleton className={css.loadingEnd} />
            </div>
          ))}
        </div>
      </section>
    </div>
  );
}
