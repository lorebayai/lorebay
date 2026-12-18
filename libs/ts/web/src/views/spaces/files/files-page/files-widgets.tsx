import { Icon } from "@lorebay/ui/icon";
import type { EvidenceForChecksProps } from "@lorebay/ui/evidence-for-checks";
import type { PinnedRecord } from "@lorebay/ui/pinned";
import { SampleRows } from "@lorebay/ui/sample-rows";
import {
  HomeStorage,
  shownStorage,
  type StorageProps,
  type StorageUsage,
} from "@lorebay/ui/storage";
import { Rows } from "@lorebay/ui/widget-content";
import { ChevronRight, Link2 } from "lucide-react";
import { PromptCopyAction } from "../../prompt-copy-action";

type FileRow = { id: string; title: string; note?: string; open?: () => void };
export type FileWidgetData = {
  isLead: boolean;
  prompt?: string;
  pins: readonly PinnedRecord[];
  access: readonly FileRow[];
  evidence: Pick<
    EvidenceForChecksProps,
    "goals" | "evidence" | "accessReports"
  >;
  /** Left out where the server gives the reader no storage for this space, or its first read failed. */
  storage?: Pick<
    StorageProps,
    | "orgName"
    | "breakdowns"
    | "projection"
    | "onTrimOlderVersions"
    | "trimDisabled"
  > & { usage: StorageUsage };
};
export function FileWidgetBody({
  kind,
  content,
  spaceId,
}: {
  kind: string;
  content: FileWidgetData;
  spaceId: string;
}) {
  switch (kind) {
    case "latest":
      return (
        <>
          <SampleRows
            variant="files"
            labels={{ filesNote: "Your agents’ results show here." }}
          />
          {content.prompt && (
            <PromptCopyAction
              text={content.prompt}
              label="Copy a prompt for your agent"
              size="page-action"
              variant="primary"
              fallbackLabel="File prompt"
            />
          )}
        </>
      );
    case "access":
      return content.access.length ? (
        <Rows
          rows={content.access.map((row) => ({
            ...row,
            icon: <Icon icon={Link2} />,
            mark: <Icon icon={ChevronRight} />,
          }))}
        />
      ) : (
        <p>No links reported</p>
      );
    case "pinned":
      return (
        <>
          <p>Nothing pinned yet</p>
          {content.isLead && <p>Owners and admins pin files here</p>}
        </>
      );
    // The page draws its own Storage; this case is the layout gallery's preview.
    case "storage": {
      if (!content.storage) return null;
      const { usage, breakdowns } = content.storage;
      const breakdown = breakdowns?.find(
        ({ spaceIds }) => spaceIds.length === 1 && spaceIds[0] === spaceId,
      );
      return (
        <HomeStorage
          {...shownStorage(usage, breakdown)}
          size="S"
          phone={false}
          preview
        />
      );
    }
    default:
      return null;
  }
}
