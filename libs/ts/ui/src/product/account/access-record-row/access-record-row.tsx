"use client";

import type { ReactNode } from "react";
import type { StateChipTone } from "../../../primitives/state-chip";
import styles from "./access-record-row.module.css";

export type AccessRecordRowProps = {
  kind: "token" | "terminal";
  name: string;
  meta: string;
  lastUsed: string;
  phoneSummary: string;
  status?: string;
  tone?: StateChipTone;
  reason?: string;
  action?: ReactNode;
};

export function AccessRecordRow({
  kind,
  name,
  meta,
  lastUsed,
  phoneSummary,
  status,
  tone = "neutral",
  reason,
  action,
}: AccessRecordRowProps) {
  return (
    <li className={styles.item} data-kind={kind}>
      <div className={styles.row}>
        <div className={styles.primary}>
          <strong className={styles.name}>
            <bdi>{name}</bdi>
          </strong>
          <span className={styles.phoneSummary}>{phoneSummary}</span>
        </div>
        <span className={styles.meta}>{meta}</span>
        <span className={styles.lastUsed}>{lastUsed}</span>
        <span className={styles.status} data-tone={tone}>
          {status}
        </span>
        <div className={styles.action}>{action}</div>
        {reason && (
          <p className={styles.reason}>
            <bdi>{reason}</bdi>
          </p>
        )}
      </div>
    </li>
  );
}
