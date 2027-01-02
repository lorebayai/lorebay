"use client";

import { useTranslations } from "#translator";
import { File, X, type LucideIcon } from "lucide-react";
import { useId, type ReactNode } from "react";
import { Icon } from "../../../icon";
import { FileListRow } from "../../files/file-list-row";
import { type FileKind } from "../../files/file-thumbnail";
import { FileUploadList } from "../../files/file-upload";
import { AttachmentRow, Group } from "../../spaces/space-list/rows";
import styles from "./reading.module.css";

export interface EntryAttachment {
  /** Tells apart files that share a name. */
  id?: string;
  name: string;
  /** The file kind's icon. */
  icon?: LucideIcon;
  /** The file cover kind for upload-style rows. */
  kind?: FileKind;
  /** Who attached it and when; both absent on a file the entry has not saved. */
  by?: string;
  date?: string;
  onOpen?: () => void;
  /** A control at the row's end, such as one that removes the file. */
  control?: ReactNode;
  /** End action for upload-style rows. */
  removeAction?: { label: string; onSelect: () => void };
}

export function EntryAttachments({
  attachments,
  variant = "reading",
  phone,
  uploadRow,
}: {
  attachments: readonly EntryAttachment[];
  variant?: "reading" | "upload";
  phone?: boolean;
  uploadRow?: ReactNode;
}) {
  const t = useTranslations();
  const headingId = useId();
  if (variant === "upload") {
    return (
      <section
        className={styles.attachmentsSection}
        aria-labelledby={headingId}
      >
        <h3 id={headingId} className={styles.attachmentsHeading}>
          {t("ui.knowledge.reading.attachments")}
        </h3>
        <FileUploadList phone={phone} embedded>
          {uploadRow}
          {attachments.map(
            ({ id, name, kind, by, date, onOpen, removeAction }, index) => (
              <FileListRow
                key={id ?? `${name}:${String(index)}`}
                variant="upload"
                id={id ?? `${name}:${String(index)}`}
                title={name}
                description={
                  by === undefined || date === undefined
                    ? undefined
                    : t.rich("ui.knowledge.reading.attachedByLine", {
                        by,
                        date,
                        name: (chunks) => (
                          <bdi className={styles.attachmentName}>{chunks}</bdi>
                        ),
                      })
                }
                cover={{ kind: kind ?? "document" }}
                phone={phone}
                onOpen={onOpen}
                action={
                  removeAction
                    ? {
                        label: removeAction.label,
                        icon: X,
                        onSelect: removeAction.onSelect,
                      }
                    : undefined
                }
              />
            ),
          )}
        </FileUploadList>
      </section>
    );
  }
  return (
    <Group title={t("ui.knowledge.reading.attachments")}>
      {attachments.map(
        ({ id, name, icon = File, by, date, onOpen, control }, index) => (
          <AttachmentRow
            key={id ?? `${name}:${String(index)}`}
            leading={<Icon icon={icon} />}
            title={onOpen ? name : <bdi dir="ltr">{name}</bdi>}
            reason={
              by === undefined || date === undefined
                ? undefined
                : t.rich("ui.knowledge.reading.attachedByLine", {
                    by,
                    date,
                    name: (chunks) => (
                      <bdi className={styles.attachmentName}>{chunks}</bdi>
                    ),
                  })
            }
            onOpen={onOpen}
            controls={control}
          />
        ),
      )}
    </Group>
  );
}
