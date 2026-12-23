import { useContext, useId } from "react";
import { useTranslations } from "#translator";

import { FrameWebBase } from "../../../../shell/app-frame";
import { allowedRouteHref } from "../../../../shell/route-navigation";
import type { Activity } from "./activity";
import { ActivityRow } from "./all";
import css from "./all.module.css";
import type { InboxViewProps } from "./inbox-model";

/** Finished results the reader hasn't opened; each row opens its task. */
export function NewForYou({
  view,
  readPending,
  mark,
}: {
  view: InboxViewProps;
  readPending: ReadonlySet<string>;
  mark: (item: Activity, read: boolean) => void;
}) {
  const base = useContext(FrameWebBase);
  const heading = useId();
  const t = useTranslations();
  const rows = view.newWork?.filter(({ id }) => view.unread.has(id));
  if (!rows?.length) return null;
  return (
    <section className={css.activityList} aria-labelledby={heading}>
      <h2 id={heading} className={css.day}>
        {t("web.catchUp.newForYou")}
      </h2>
      <ul className={css.activityRows}>
        {rows.map((item) => (
          <ActivityRow
            key={item.id}
            item={item}
            actors={view.actors}
            org={view.org}
            spaces={view.spaces}
            readTime={view.readTime}
            unread
            error={view.errors?.[item.id]}
            readPending={readPending}
            mark={mark}
            href={allowedRouteHref(
              base,
              view.navigation,
              item.href,
              undefined,
              { spaceId: item.space },
            )}
            onNavigate={view.navigation.onNavigate}
          />
        ))}
      </ul>
    </section>
  );
}
