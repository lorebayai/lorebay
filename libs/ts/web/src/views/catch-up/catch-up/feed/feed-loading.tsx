"use client";

import { useTranslations } from "#translator";
import { Card } from "@lorebay/ui/card";
import type { Translate } from "@lorebay/ui/messages";
import { PageHeader } from "@lorebay/ui/page-header";
import { Skeleton } from "@lorebay/ui/skeleton";
import css from "./feed-view.module.css";

export function feedTitle(t: Translate): string {
  return t("web.shell.feed.title");
}

export function FeedLoading() {
  const t = useTranslations();
  return (
    <>
      <PageHeader title={feedTitle(t)} />
      <div
        className={css.loading}
        role="status"
        aria-label={t("web.shell.feed.loading")}
        aria-busy="true"
      >
        <Skeleton className={css.loadingDate} />
        {[1, 2].map((card) => (
          <Card key={card} className={css.loadingCard} aria-hidden="true">
            <div className={css.loadingHeading}>
              <Skeleton className={css.loadingTile} shape="block" />
              <div>
                <Skeleton className={css.loadingTitle} />
                <Skeleton className={css.loadingDate} />
              </div>
            </div>
            <div className={css.loadingQuote}>
              <Skeleton />
              <Skeleton />
            </div>
            {[1, 2].map((row) => (
              <div className={css.loadingRow} key={row}>
                <Skeleton className={css.loadingActor} shape="block" />
                <Skeleton />
              </div>
            ))}
          </Card>
        ))}
      </div>
    </>
  );
}
