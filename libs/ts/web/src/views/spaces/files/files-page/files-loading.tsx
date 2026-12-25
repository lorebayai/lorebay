"use client";

import { useTranslations } from "#translator";
import type { Translate } from "@lorebay/ui/messages";
import { PageHeader } from "@lorebay/ui/page-header";
import { Skeleton } from "@lorebay/ui/skeleton";
import css from "./files-page-view.module.css";

export function filesTitle(t: Translate): string {
  return t("web.spaces.filesPage.title");
}

export function FilesPageLoading() {
  const t = useTranslations();
  return (
    <>
      <PageHeader className={css.loadingHeader} title={filesTitle(t)} />
      <div
        className={css.loading}
        role="status"
        aria-busy="true"
        aria-label={t("web.spaces.filesPage.loading")}
      >
        <Skeleton className={css.searchPlaceholder} shape="block" />
        <div className={css.placeholders}>
          {[1, 2, 3, 4, 5].map((slot) => (
            <Skeleton key={slot} shape="block" />
          ))}
        </div>
      </div>
    </>
  );
}
