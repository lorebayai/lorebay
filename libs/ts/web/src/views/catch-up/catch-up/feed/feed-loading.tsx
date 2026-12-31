"use client";

import { useTranslations } from "#translator";
import { Card } from "@lorebay/ui/card";
import type { Translate } from "@lorebay/ui/messages";
import { PageHeader } from "@lorebay/ui/page-header";
import { Skeleton } from "@lorebay/ui/skeleton";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import css from "./feed-view.module.css";

export function feedTitle(t: Translate): string {
  return t("web.shell.feed.title");
}

export function FeedLoading({
  hidePhoneTitle = false,
}: {
  hidePhoneTitle?: boolean;
} = {}) {
  const t = useTranslations();
  const title = feedTitle(t);
  return (
    <div className={css.page}>
      {hidePhoneTitle ? (
        <VisuallyHidden render={<h1 />}>{title}</VisuallyHidden>
      ) : (
        <PageHeader className={css.header} title={title} />
      )}
      <div
        className={css.loading}
        role="status"
        aria-label={t("web.shell.feed.loading")}
        aria-busy="true"
      >
        <Skeleton className={css.loadingDate} />
        {[1, 2].map((card) => (
          <Card key={card} className={css.loadingCard} aria-hidden="true">
            <Skeleton className={css.loadingTile} shape="block" />
            <div className={css.loadingLines}>
              <Skeleton className={css.loadingTitle} />
              <Skeleton className={css.loadingSummary} />
            </div>
          </Card>
        ))}
      </div>
    </div>
  );
}
