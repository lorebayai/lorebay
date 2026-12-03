"use client";

import { ChevronRight, KeyRound, Terminal } from "lucide-react";
import type { MouseEventHandler } from "react";
import { Icon } from "../../../icon";
import type { StateChipTone } from "../../../primitives/state-chip";
import styles from "./access-record-row.module.css";

export type AccessRecordRowProps = {
  kind: "token" | "terminal";
  name: string;
  description: string;
  status: string;
  tone?: StateChipTone;
  expanded?: boolean;
  onClick: MouseEventHandler<HTMLButtonElement>;
};

export function AccessRecordRow({
  kind,
  name,
  description,
  status,
  tone = "on",
  expanded,
  onClick,
}: AccessRecordRowProps) {
  return (
    <li className={styles.item}>
      <button
        type="button"
        className={styles.row}
        aria-expanded={expanded ?? false}
        onClick={onClick}
      >
        <span className={styles.icon}>
          <Icon icon={kind === "token" ? KeyRound : Terminal} />
        </span>
        <span className={styles.words}>
          <strong>{name}</strong>
          <span>{description}</span>
        </span>
        <span className={styles.end}>
          <span className={styles.status} data-tone={tone}>
            {status}
          </span>
          <Icon icon={ChevronRight} />
        </span>
      </button>
    </li>
  );
}
