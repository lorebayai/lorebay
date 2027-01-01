import { Link } from "@lorebay/ui/link";
import { LoadMore } from "@lorebay/ui/load-more";
import { useContext, useId, useRef } from "react";
import { flushSync } from "react-dom";
import { useFormats } from "@lorebay/ui/format";
import { useTranslations } from "#translator";

import { FrameWebBase } from "../../../../shell/app-frame";
import { allowedRouteHref } from "../../../../shell/route-navigation";
import type { Activity } from "./activity";
import { ActivityRow } from "./all";
import css from "./all.module.css";
import { type InboxDisplayChoice } from "./inbox-controls";
import { type InboxViewProps, pagingStates } from "./inbox-model";

const desktopLimit = 3;
const phoneLimit = 3;

/** Finished results the reader hasn't opened; compact links lead straight to each task. */
export function NewForYou({
  view,
  display,
  readPending,
  mark,
  all,
  onShowAll,
}: {
  view: InboxViewProps;
  display?: InboxDisplayChoice;
  readPending: ReadonlySet<string>;
  mark: (item: Activity, read: boolean) => void;
  /** Every loaded result shows, not only the newest. */
  all: boolean;
  onShowAll: () => void;
}) {
  const base = useContext(FrameWebBase);
  const heading = useId();
  const section = useRef<HTMLElement>(null);
  const list = useRef<HTMLUListElement>(null);
  const fmt = useFormats();
  const t = useTranslations();
  const loaded = view.newWork ?? [];
  const rows = loaded.filter(({ id }) => view.unread.has(id));
  // Once paging ends every row is here, and the first page's total may be stale.
  const unloaded =
    view.newWorkOlder === "done"
      ? 0
      : (view.newWorkTotal ?? loaded.length) - loaded.length;
  const total = rows.length + Math.max(0, unloaded);
  const limit = view.phone ? phoneLimit : desktopLimit;
  const more = view.newWorkOlder && view.newWorkOlder !== "done";
  const folded = !all && total > limit;
  const remaining = Math.max(0, total - limit);
  if (!rows.length && !more) return null;

  function showAll(keyboard: boolean) {
    flushSync(onShowAll);
    // The button leaves with the press; a keyboard reader goes on from the first row it opened.
    if (keyboard)
      list.current?.children
        .item(limit)
        ?.querySelector<HTMLElement>("a, button")
        ?.focus();
  }

  return (
    <section
      ref={section}
      className={[css.activityList, css.newForYou].filter(Boolean).join(" ")}
      aria-labelledby={heading}
    >
      <div className={css.newForYouHead}>
        <h2 id={heading} className={css.day}>
          {t("web.catchUp.newForYou")}
          {!folded && <span className={css.dayTotal}>{fmt.number(total)}</span>}
        </h2>
        {folded && (
          <Link
            variant="place"
            className={css.newForYouToggle}
            render={
              <button
                type="button"
                onClick={(event) => {
                  showAll(event.detail === 0);
                }}
              />
            }
          >
            {view.phone
              ? t("web.catchUp.moreFinishedCount", { count: remaining })
              : t("web.catchUp.showAllFinished", { count: total })}
          </Link>
        )}
      </div>
      {!all ? (
        <ul ref={list} className={css.newForYouLinks}>
          {rows.slice(0, limit).map((item) => {
            const href = allowedRouteHref(
              base,
              view.navigation,
              item.href,
              undefined,
              { spaceId: item.space },
            );
            const label = item.title || item.object || item.text || "";
            return (
              <li key={item.id}>
                <Link
                  variant="place"
                  href={href}
                  onClick={(event) => {
                    if (!href || !view.navigation.onNavigate) return;
                    if (
                      event.metaKey ||
                      event.ctrlKey ||
                      event.shiftKey ||
                      event.altKey
                    )
                      return;
                    event.preventDefault();
                    view.navigation.onNavigate(href);
                  }}
                >
                  <bdi>{label}</bdi>
                </Link>
              </li>
            );
          })}
        </ul>
      ) : (
        <ul ref={list} className={css.activityRows}>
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
              phone={view.phone}
              display={display}
            />
          ))}
        </ul>
      )}
      {all && view.newWorkOlder && (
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
