import { Icon } from "@lorebay/ui/icon";
import { CopyButton } from "@lorebay/ui/copy-button";
import type { EvidenceForChecksProps } from "@lorebay/ui/evidence-for-checks";
import type { PinnedRecord } from "@lorebay/ui/pinned";
import { LatestResultsSample } from "@lorebay/ui/latest-results";
import { ManualCopy } from "@lorebay/ui/manual-copy";
import type { StorageProps, StorageUsage } from "@lorebay/ui/storage";
import { Rows } from "@lorebay/ui/widget-content";
import { ChevronRight, Link2 } from "lucide-react";
import { useState } from "react";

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
  /** Left out where the server gives the reader no storage for this space. */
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
}: {
  kind: string;
  content: FileWidgetData;
}) {
  switch (kind) {
    case "latest":
      return (
        <>
          <LatestResultsSample />
          <p>Your agents’ results show here.</p>
          {content.prompt && (
            <FilePromptCopy key={content.prompt} prompt={content.prompt} />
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
    default:
      return null;
  }
}

function FilePromptCopy({ prompt }: { prompt: string }) {
  const [manual, setManual] = useState({ attempt: 0, shown: false });
  return (
    <>
      <CopyButton
        text={prompt}
        label="Copy a prompt for your agent"
        size="page-action"
        variant="primary"
        failureAnnouncement=""
        onResult={(result) => {
          setManual(({ attempt }) => ({
            attempt: result === "failed" ? attempt + 1 : attempt,
            shown: result === "failed",
          }));
        }}
      />
      {manual.shown && (
        <ManualCopy key={manual.attempt} value={prompt} label="File prompt" />
      )}
    </>
  );
}
