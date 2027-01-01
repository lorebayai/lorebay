"use client";

import { useTranslations } from "#translator";
import { File, type LucideIcon } from "lucide-react";
import type { ReactNode } from "react";
import { Icon } from "../../../icon";
import { AttachmentRow, Group } from "../../spaces/space-list/rows";
import styles from "./reading.module.css";

export interface EntryAttachment {
  /** Tells apart files that share a name. */
  id?: string;
  name: string;
  /** The file kind's icon. */
  icon?: LucideIcon;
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
