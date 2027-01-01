"use client";

import { useTranslations } from "#translator";
import type { Translate } from "@lorebay/ui/messages";
import { Skeleton } from "@lorebay/ui/skeleton";
import css from "./files-list-view.module.css";

export function filesTitle(t: Translate): string {
  return t("web.spaces.filesPage.title");
}

export function FilesPageLoading({ phone = false }: { phone?: boolean }) {
  const t = useTranslations();
  return (
    <div
      className={css.page}
      role="status"
      aria-busy="true"
      aria-label={t("web.spaces.filesPage.loading")}
    >
      <div className={css.topBar} data-space-tab-heading="">
        <h1 className={css.title}>{filesTitle(t)}</h1>
      </div>
      <Skeleton className={css.loadingToolbar} shape="block" />
      <div className={phone ? css.rows : css.grid}>
        {[1, 2, 3, 4, 5, 6, 7, 8].map((slot) => (
          <Skeleton
            key={slot}
            className={phone ? css.loadingRow : css.loadingTile}
            shape="block"
          />
        ))}
      </div>
    </div>
  );
}
