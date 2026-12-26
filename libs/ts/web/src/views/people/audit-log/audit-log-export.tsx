"use client";

import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import { OutcomeLine, type WriteOutcome } from "@lorebay/ui/outcome-line";
import { Lock } from "lucide-react";
import { useId, useRef, useState, type ReactNode } from "react";
import { peopleText } from "../members/model";
import type { AuditFilters } from "./model";
import styles from "./audit-log-view.module.css";

type ExportRefusal = { refusal: string } | { organization: string };
type ExportOutcome = WriteOutcome & { refusal?: ExportRefusal };

export interface AuditLogExportProps {
  filters: AuditFilters;
  /** Resolves once the file is saved or the server refuses, and rejects when it can't finish. */
  onExport: (filters: AuditFilters) => Promise<ExportRefusal | undefined>;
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
  const [outcome, setOutcome] = useState<ExportOutcome | undefined>(
    initialOutcome,
  );
  const pending = outcome?.kind === "pending";
  const refused = outcome?.kind === "refused";

  async function run() {
    if (pending || refused) return;
    setOutcome({ kind: "pending" });
    try {
      const result = await onExport(filters);
      setOutcome(result && { kind: "refused", refusal: result });
    } catch {
      setOutcome({ kind: "failed" });
    }
  }

  const refusal = outcome?.refusal;
  const message =
    refusal && "organization" in refusal
      ? t("web.audit.auditLogClient.exportAdmins", {
          organization: `\u2068${peopleText(t, refusal.organization)}\u2069`,
        })
      : refusal
        ? peopleText(t, refusal.refusal)
        : outcome?.message
          ? peopleText(t, outcome.message)
          : outcome?.kind === "failed"
            ? t("web.audit.auditLogExport.couldntExportTheAuditLog")
            : undefined;

  return (
    <div className={styles.export}>
      <OutcomeLine
        id={outcomeId}
        className={styles.exportOutcome}
        outcome={
          pending || !outcome ? undefined : { kind: outcome.kind, message }
        }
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
