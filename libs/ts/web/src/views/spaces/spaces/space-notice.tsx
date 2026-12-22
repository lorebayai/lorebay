import { Banner } from "@lorebay/ui/banner";
import { FolderInput } from "lucide-react";

import { OfflineNotice } from "../../../shell/state-view";

export type SpaceNoticeData = { kind: "offline"; onRetry: () => void };

export function SpaceNotice({ notice }: { notice?: SpaceNoticeData }) {
  return notice ? (
    <OfflineNotice onRetry={notice.onRetry}>
      You’re offline. This is the last saved copy.
    </OfflineNotice>
  ) : null;
}

export function SpaceMovedBanner() {
  return (
    <Banner
      tone="neutral"
      titleElement="span"
      icon={FolderInput}
      title="This space moved."
      data-space-moved=""
    />
  );
}
