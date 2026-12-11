"use client";

import { Button } from "@lorebay/ui/button";
import { OutcomeLine, type WriteOutcome } from "@lorebay/ui/outcome-line";
import { useRef, useState, type ReactNode } from "react";
import { peopleText } from "../members/model";
import type { AuditFilters } from "./model";
import styles from "./audit-log-view.module.css";

export interface AuditLogExportProps {
  filters: AuditFilters;
  /** Resolves once the file is saved or the server refuses, and rejects when it can't finish. */
  onExport: (filters: AuditFilters) => Promise<{ refusal: string } | undefined>;
  initialOutcome?: WriteOutcome;
}

export function AuditLogExport({
  filters,
  onExport,
  initialOutcome,
}: AuditLogExportProps): ReactNode {
  const button = useRef<HTMLButtonElement>(null);
  const [outcome, setOutcome] = useState(initialOutcome);
  const pending = outcome?.kind === "pending";

  async function run() {
    if (pending) return;
    setOutcome({ kind: "pending" });
    try {
      const result = await onExport(filters);
      setOutcome(
        result && { kind: "refused", message: peopleText(result.refusal) },
      );
    } catch {
      setOutcome({
        kind: "failed",
        message: "Couldn’t export the audit log.",
      });
    }
  }

  return (
    <div className={styles.export}>
      <OutcomeLine
        className={styles.exportOutcome}
        outcome={pending ? undefined : outcome}
        onRetry={() => {
          button.current?.focus();
          void run();
        }}
      />
      <Button
        ref={button}
        type="button"
        variant="secondary"
        loading={pending}
        onClick={run}
      >
        Export CSV
      </Button>
    </div>
  );
}
