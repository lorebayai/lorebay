"use client";

import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import { OutcomeLine, type WriteOutcome } from "@lorebay/ui/outcome-line";
import { Lock } from "lucide-react";
import { useId, useRef, useState, type ReactNode } from "react";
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
  const t = useTranslations();
  const button = useRef<HTMLButtonElement>(null);
  const outcomeId = useId();
  const [outcome, setOutcome] = useState(initialOutcome);
  const pending = outcome?.kind === "pending";
  const refused = outcome?.kind === "refused";

  async function run() {
    if (pending || refused) return;
    setOutcome({ kind: "pending" });
    try {
      const result = await onExport(filters);
      setOutcome(
        result && { kind: "refused", message: peopleText(result.refusal) },
      );
    } catch {
      setOutcome({
        kind: "failed",
        message: t("web.audit.auditLogExport.couldntExportTheAuditLog"),
      });
    }
  }

  return (
    <div className={styles.export}>
      <OutcomeLine
        id={outcomeId}
        className={styles.exportOutcome}
        outcome={pending ? undefined : outcome}
        onRetry={() => {
          button.current?.focus();
          void run();
        }}
      />
      <Button
        ref={button}
        className={styles.exportButton}
        type="button"
        variant="secondary"
        loading={pending}
        disabled={refused}
        focusableWhenDisabled
        aria-describedby={refused ? outcomeId : undefined}
        leadingIcon={refused ? Lock : undefined}
        onClick={run}
      >
        {t("web.audit.auditLogExport.exportCsv")}
      </Button>
    </div>
  );
}
