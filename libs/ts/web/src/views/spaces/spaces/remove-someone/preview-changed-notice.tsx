"use client";

import { useTranslations } from "#translator";
import { Notice } from "@lorebay/ui/notice";

/** Pinned above the buttons when a sheet's facts grew after it opened. */
export function PreviewChangedNotice() {
  const t = useTranslations();
  return (
    <Notice tone="warning" role="alert">
      {t("web.spaceManage.previewChanged")}
    </Notice>
  );
}
