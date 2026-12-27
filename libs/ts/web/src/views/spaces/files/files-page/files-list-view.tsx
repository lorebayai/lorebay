"use client";

import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import { FileListRow, type FileListRowProps } from "@lorebay/ui/file-list-row";
import { PageHeader } from "@lorebay/ui/page-header";
import { Pinned, type PinnedRecord } from "@lorebay/ui/pinned";
import { ChevronRight } from "lucide-react";
import { FrameOfflineNotice } from "../../../../shell/frame-offline-notice";
import { filesTitle } from "./files-loading";
import css from "./files-list-view.module.css";

export type FilesListViewProps = {
  spaceId: string;
  count: string;
  rows: readonly FileListRowProps[];
  phone: boolean;
  onAllFiles?: () => void;
  pinned?: {
    records: readonly PinnedRecord[];
    failed?: boolean;
    onRetry: () => void;
  };
};

/** Direct list layout for a small space or when files exist without result cards. */
export function FilesListView({
  spaceId,
  count,
  rows,
  phone,
  onAllFiles,
  pinned,
}: FilesListViewProps) {
  const t = useTranslations();
  const title = filesTitle(t);
  const showPinned = Boolean(
    pinned && (pinned.records.length > 0 || pinned.failed),
  );
  return (
    <div className={css.page}>
      <PageHeader
        className={css.header}
        title={title}
        description={count}
        actions={
          onAllFiles ? (
            <Button
              variant="ghost"
              size="page-action"
              trailingIcon={ChevronRight}
              onClick={onAllFiles}
            >
              {t("web.files.filesPage.allFiles")}
            </Button>
          ) : undefined
        }
      />
      <FrameOfflineNotice />
      <ul
        className={css.rows}
        role="list"
        aria-label={title}
        data-list-keys="[data-file]"
        data-list-opener="[data-open-file]"
      >
        {rows.map((row) => (
          <FileListRow key={row.id} {...row} phone={phone} />
        ))}
      </ul>
      {showPinned && pinned && (
        <Pinned
          headingLevel={2}
          size={phone ? "phone" : "M"}
          state={
            pinned.failed
              ? { kind: "failed", onRetry: pinned.onRetry }
              : undefined
          }
          context={{ page: "space", spaceId, view: "files" }}
          pins={pinned.records}
        />
      )}
    </div>
  );
}
