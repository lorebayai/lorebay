import { Button } from "@lorebay/ui/button";
import { LoadMore } from "@lorebay/ui/load-more";
import { useContext, useId, useLayoutEffect, useRef, useState } from "react";
import { flushSync } from "react-dom";
import { useTranslations } from "#translator";

import { FrameWebBase } from "../../../../shell/app-frame";
import { scrollContainer } from "../../../../shell/list-motion";
import { allowedRouteHref } from "../../../../shell/route-navigation";
import type { Activity } from "./activity";
import { ActivityRow } from "./all";
import css from "./all.module.css";
import { type InboxViewProps, pagingStates } from "./inbox-model";

const newest = 3;

/** Finished results the reader hasn't opened; each row opens its task. */
export function NewForYou({
  view,
  readPending,
  mark,
  all,
  onShowAll,
}: {
  view: InboxViewProps;
  readPending: ReadonlySet<string>;
  mark: (item: Activity, read: boolean) => void;
  /** Every loaded result shows, not only the newest. */
  all: boolean;
  onShowAll: () => void;
}) {
  const base = useContext(FrameWebBase);
  const heading = useId();
  const section = useRef<HTMLElement>(null);
  const [crowded, setCrowded] = useState(false);
  const list = useRef<HTMLUListElement>(null);
  const t = useTranslations();
  const loaded = view.newWork ?? [];
  const rows = loaded.filter(({ id }) => view.unread.has(id));
  const unloaded = (view.newWorkTotal ?? loaded.length) - loaded.length;
  const total = rows.length + Math.max(0, unloaded);
  const more = view.newWorkOlder && view.newWorkOlder !== "done";
  const folded = !all && total > newest;
  const limit = crowded && view.phone ? newest - 1 : newest;

  // On a short phone, or under long titles, three rows push what waits off the first screen.
  useLayoutEffect(() => {
    if (!view.phone || !folded || crowded || !view.count) return;
    const first =
      section.current?.parentElement?.querySelector<HTMLElement>(
        "[data-queue-row]",
      );
    const screen = first && scrollContainer(first);
    if (!screen || screen.scrollTop) return;
    const { top, height } = first.getBoundingClientRect();
    const end = screen.getBoundingClientRect().top + screen.clientHeight;
    if (top + height / 2 > end) setCrowded(true);
  }, [view.phone, view.count, view.status, folded, crowded]);
  if (!rows.length && !more) return null;

  function showAll(keyboard: boolean) {
    flushSync(onShowAll);
    // The button leaves with the press; a keyboard reader goes on from the first row it opened.
    if (keyboard)
      list.current?.children[limit]
        ?.querySelector<HTMLElement>("a, button")
        ?.focus();
  }

  return (
    <section
      ref={section}
      className={css.activityList}
      aria-labelledby={heading}
    >
      <h2 id={heading} className={css.day}>
        {t("web.catchUp.newForYou")}{" "}
        <span className={css.dayTotal}>{total}</span>
      </h2>
      <ul ref={list} className={css.activityRows}>
        {(folded ? rows.slice(0, limit) : rows).map((item) => (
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
      {folded && (
        <div className={css.showAll}>
          <Button
            variant="secondary"
            size="page-action"
            onClick={(event) => {
              showAll(event.detail === 0);
            }}
          >
            {t("web.catchUp.showAllFinished", { count: total })}
          </Button>
        </div>
      )}
      {!folded && view.newWorkOlder && (
        <LoadMore
          state={pagingStates[view.newWorkOlder]}
          label={t("web.catchUp.moreFinished")}
          loadingLabel={t("web.catchUp.loadingFinished")}
          failedLabel={t("web.catchUp.finishedFailed")}
          endLabel={t("web.catchUp.finishedEnd")}
          onLoad={() => view.onLoadNewWork?.()}
        />
      )}
    </section>
  );
}
