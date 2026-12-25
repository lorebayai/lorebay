import { useTranslations } from "#translator";
import { Banner } from "@lorebay/ui/banner";
import { FolderInput } from "lucide-react";

import { OfflineNotice } from "../../../shell/state-view";

export type SpaceNoticeData = { kind: "offline"; onRetry: () => void };

export function SpaceNotice({ notice }: { notice?: SpaceNoticeData }) {
  const t = useTranslations();
  return notice ? (
    <OfflineNotice onRetry={notice.onRetry}>
      {t("web.spaces.spaceNotice.offline")}
    </OfflineNotice>
  ) : null;
}

export function SpaceMovedBanner() {
  const t = useTranslations();
  return (
    <Banner
      tone="neutral"
      titleElement="span"
      icon={FolderInput}
      title={t("web.spaces.spaceNotice.moved")}
      data-space-moved=""
    />
  );
}
