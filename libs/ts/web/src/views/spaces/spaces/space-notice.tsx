import { OfflineNotice } from "../../../shell/state-view";

export type SpaceNoticeData = { kind: "offline"; onRetry: () => void };

export function SpaceNotice({ notice }: { notice?: SpaceNoticeData }) {
  return notice ? (
    <OfflineNotice onRetry={notice.onRetry}>
      You’re offline. This is the last saved copy.
    </OfflineNotice>
  ) : null;
}
