"use client";

import { useTranslations } from "#translator";
import { ImageIcon } from "lucide-react";
import type { ReactNode } from "react";
import { Icon } from "../../../icon";
import { AttachmentRow, Face, Group } from "../../spaces/space-list/rows";
import styles from "./reading.module.css";

export interface EntryAttachment {
  /** Tells apart files that share a name. */
  id?: string;
  name: string;
  /** Who attached it and when; both absent on a file the entry has not saved. */
  by?: string;
  date?: string;
  onOpen?: () => void;
  /** A control at the row's end, such as one that removes the file. */
  control?: ReactNode;
}

export function EntryAttachments({
  attachments,
}: {
  attachments: readonly EntryAttachment[];
}) {
  const t = useTranslations();
  return (
    <Group title={t("ui.knowledge.reading.attachments")}>
      {attachments.map(({ id, name, by, date, onOpen, control }, index) => (
        <AttachmentRow
          key={id ?? `${name}:${String(index)}`}
          leading={<Icon icon={ImageIcon} />}
          title={onOpen ? name : <bdi dir="ltr">{name}</bdi>}
          reason={
            by === undefined || date === undefined ? undefined : (
              <span className={styles.attachmentByline}>
                {t.rich("ui.knowledge.reading.attachedByLine", {
                  by,
                  date,
                  label: (chunks) => (
                    <span className={styles.attachmentLabel}>{chunks}</span>
                  ),
                  author: (chunks) => (
                    <span className={styles.attachmentAuthor}>{chunks}</span>
                  ),
                  face: () => (
                    <span className={styles.attachmentFace}>
                      <Face name={by} />
                    </span>
                  ),
                  name: (chunks) => (
                    <bdi className={styles.attachmentName}>{chunks}</bdi>
                  ),
                  when: (chunks) => (
                    <span className={styles.attachmentDate}>{chunks}</span>
                  ),
                })}
              </span>
            )
          }
          onOpen={onOpen}
          controls={control}
        />
      ))}
    </Group>
  );
}
