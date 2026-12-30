"use client";

import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import { OutcomeLine, type WriteOutcome } from "@lorebay/ui/outcome-line";
import { Download, Lock } from "lucide-react";
import { useId, useRef, useState, type ReactNode } from "react";
import { peopleText } from "../members/model";
import type { AuditFilters } from "./model";
import styles from "./audit-log-view.module.css";

export type AuditExportRefusal = { refusal: string } | { organization: string };
type ExportOutcome = WriteOutcome & { refusal?: AuditExportRefusal };

export interface AuditLogExportProps {
  filters: AuditFilters;
  /** Resolves once the file is saved or the server refuses, and rejects when it can't finish. */
  onExport?: (filters: AuditFilters) => Promise<AuditExportRefusal | undefined>;
  initialOutcome?: WriteOutcome;
  state?: ReturnType<typeof useAuditExport>;
}

export function useAuditExport({
  filters,
  onExport,
  initialOutcome,
}: {
  filters: AuditFilters;
  onExport?: AuditLogExportProps["onExport"];
  initialOutcome?: WriteOutcome;
}) {
  const t = useTranslations();
  const outcomeId = useId();
  const [outcome, setOutcome] = useState<ExportOutcome | undefined>(
    initialOutcome,
  );
  const pending = outcome?.kind === "pending";
  const refused = outcome?.kind === "refused";

  async function run() {
    if (!onExport || pending || refused) return;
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

  return {
    outcomeId,
    outcome: pending || !outcome ? undefined : { kind: outcome.kind, message },
    pending,
    refused,
    run,
  };
}

export function AuditLogExport({
  filters,
  onExport,
  initialOutcome,
  state: suppliedState,
}: AuditLogExportProps): ReactNode {
  const t = useTranslations();
  const button = useRef<HTMLButtonElement>(null);
  const localState = useAuditExport({ filters, onExport, initialOutcome });
  const state = suppliedState ?? localState;

  return (
    <div className={styles.export}>
      <OutcomeLine
        id={state.outcomeId}
        className={styles.exportOutcome}
        outcome={state.outcome}
        onRetry={() => {
          button.current?.focus();
          void state.run();
        }}
      />
      <Button
        ref={button}
        className={styles.exportButton}
        type="button"
        variant="secondary"
        size="sm"
        loading={state.pending}
        disabled={state.refused}
        focusableWhenDisabled
        aria-describedby={state.refused ? state.outcomeId : undefined}
        leadingIcon={state.refused ? Lock : Download}
        onClick={() => {
          void state.run();
        }}
      >
        {t("web.audit.auditLogExport.export")}
      </Button>
    </div>
  );
}
