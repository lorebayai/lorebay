"use client";

import { Button } from "@lorebay/ui/button";
import type { Formats } from "@lorebay/ui/format";
import type { Translate } from "@lorebay/ui/messages";
import { Notice } from "@lorebay/ui/notice";
import { SettingsRow } from "@lorebay/ui/settings-row";
import { Download } from "lucide-react";
import {
  Children,
  Fragment,
  isValidElement,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";

import type { ExportRecord } from "../../api/exports";
import { ExportProgressMeter } from "./export-progress";
import css from "./export-progress.module.css";

export type ExportScope =
  | {
      readonly kind: "space";
      readonly namespaceId: string;
      readonly spaceId: string;
      readonly name: string;
    }
  | { readonly kind: "personal"; readonly namespaceId: string }
  | {
      readonly kind: "org";
      readonly namespaceId: string;
      readonly name: string;
    };

export type ExportRowData = {
  readonly id: "export";
  readonly label: string;
  readonly value: ReactNode;
  readonly hint?: ReactNode;
  readonly action?: ReactNode;
};

export type ExportDialogData = {
  readonly intent: "export";
  readonly title: string;
  readonly description: string;
  readonly children: ReactNode;
  readonly label: string;
  readonly cancelLabel: string;
  readonly backLabel: string;
};

export function exportDownloadHref(
  webBase: string,
  exportId: string,
  scope: ExportScope,
): string {
  const url = new URL(
    webBase.replace(/\/+$/u, "") +
      `/web/exports/${encodeURIComponent(exportId)}`,
  );
  url.searchParams.set("namespace", scope.namespaceId);
  if (scope.kind === "space") url.searchParams.set("space", scope.spaceId);
  return `${url.pathname}${url.search}`;
}

export function isExportExpired(
  record: ExportRecord | null,
  now: number,
): boolean {
  return (
    record?.state === "ready" &&
    record.expires_at !== null &&
    Date.parse(record.expires_at) <= now
  );
}

export function isExportReady(
  record: ExportRecord | null,
  now: number,
): boolean {
  return record?.state === "ready" && !isExportExpired(record, now);
}

export function exportActions(action: ReactNode, stacked: boolean): ReactNode {
  if (!stacked || !isValidElement<{ children?: ReactNode }>(action)) {
    return action;
  }
  const items =
    action.type === Fragment ? Children.toArray(action.props.children) : [];
  return items.length === 2 ? [items[1], items[0]] : action;
}

export function ExportRowFrame({
  row,
  compact = false,
  showAction = true,
}: {
  row: ExportRowData;
  compact?: boolean;
  showAction?: boolean;
}) {
  const rowRef = useRef<HTMLDivElement>(null);
  const [narrow, setNarrow] = useState(false);
  useLayoutEffect(() => {
    const node = rowRef.current;
    if (!node || compact || typeof ResizeObserver === "undefined") {
      return;
    }
    const update = () => {
      setNarrow(node.getBoundingClientRect().width <= 440);
    };
    update();
    const observer = new ResizeObserver(update);
    observer.observe(node);
    return () => {
      observer.disconnect();
    };
  }, [compact]);
  const stacked = compact || narrow;
  return (
    <SettingsRow
      ref={rowRef}
      className={css.exportRow}
      data-stacked-actions={stacked ? "" : undefined}
      variant="profile"
      stackValue
      label={row.label}
      value={row.value}
      hint={row.hint}
      action={
        showAction && row.action ? (
          <div className={css.rowActions}>
            {exportActions(row.action, stacked)}
          </div>
        ) : undefined
      }
    />
  );
}

export function exportRow({
  t,
  fmt,
  scope,
  record,
  now,
  conflict,
  error,
  pollError,
  onStart,
  downloadHref,
  editing = false,
  compact = false,
}: {
  t: Translate;
  fmt: Pick<Formats, "date" | "time" | "size">;
  scope: ExportScope;
  record: ExportRecord | null;
  now: number;
  conflict?: string;
  error?: string;
  pollError?: boolean;
  onStart: () => void;
  downloadHref?: string;
  editing?: boolean;
  compact?: boolean;
}): ExportRowData {
  const label = t("web.dataExport.export.label");
  const startActionFor = (variant: "secondary" | "ghost") => (
    <Button variant={variant} size="page-action" onClick={onStart}>
      {t("web.dataExport.export.action")}
    </Button>
  );
  const startAction = startActionFor("secondary");
  const expired = isExportExpired(record, now);
  const ready = record !== null && isExportReady(record, now);

  if (ready && downloadHref) {
    const size = record.size !== null ? fmt.size(record.size) : undefined;
    const expires =
      record.expires_at !== null
        ? `${fmt.date(record.expires_at, now)}, ${fmt.time(record.expires_at)}`
        : undefined;
    const value =
      size && expires
        ? t("web.dataExport.export.readyWithSizeUntil", { size, expires })
        : size
          ? t("web.dataExport.export.readyWithSize", { size })
          : expires
            ? t("web.dataExport.export.readyUntil", { expires })
            : t("web.dataExport.export.ready");
    const readyHint = t("web.dataExport.export.readyHint");
    const readyRefusal = error ? (
      <bdi>{error}</bdi>
    ) : conflict ? (
      <>
        <bdi>{conflict}</bdi> {t("web.dataExport.export.conflictHint")}
      </>
    ) : undefined;
    return {
      id: "export",
      label,
      value,
      hint: readyRefusal ? (
        <div className={css.exportHints}>
          <p>{readyHint}</p>
          <Notice
            role="alert"
            tone={error ? "danger" : "warning"}
            variant="tinted"
          >
            {readyRefusal}
          </Notice>
        </div>
      ) : (
        readyHint
      ),
      action: (
        <>
          {startActionFor(editing ? "ghost" : "secondary")}
          <Button
            variant={editing ? "secondary" : "primary"}
            size="page-action"
            leadingIcon={Download}
            render={<a href={downloadHref} />}
          >
            {t("web.dataExport.export.download")}
          </Button>
        </>
      ),
    };
  }

  if (error) {
    return {
      id: "export",
      label,
      value: <bdi>{error}</bdi>,
      action: startAction,
    };
  }

  if (conflict) {
    return {
      id: "export",
      label,
      value: <bdi>{conflict}</bdi>,
      hint: t("web.dataExport.export.conflictHint"),
      action: startAction,
    };
  }

  if (record?.state === "running") {
    const progress = record.progress;
    const counted = progress !== null && progress.total > 0;
    const progressText = counted
      ? t("web.dataExport.export.runningProgress", {
          done: progress.done,
          total: progress.total,
        })
      : t("web.dataExport.export.running");
    const runningHint = pollError
      ? t("web.dataExport.export.refreshError")
      : scope.kind === "space"
        ? t("web.dataExport.export.runningHint")
        : t("web.dataExport.export.runningStartedByYouHint", {
            date: fmt.date(record.started_at, now),
            time: fmt.time(record.started_at),
          });
    return {
      id: "export",
      label,
      value: (
        <ExportProgressMeter
          done={progress?.done}
          total={progress?.total}
          label={progressText}
          meterLabel={t("web.dataExport.export.progressLabel")}
          compact={compact}
        />
      ),
      hint: runningHint,
    };
  }

  if (expired) {
    return {
      id: "export",
      label,
      value: t("web.dataExport.export.expired"),
      hint: t("web.dataExport.export.expiredHint"),
      action: startAction,
    };
  }

  if (record?.state === "failed") {
    return {
      id: "export",
      label,
      value: t("web.dataExport.export.failed"),
      hint: t("web.dataExport.export.failedHint"),
      action: startAction,
    };
  }

  if (record?.state === "voided") {
    return {
      id: "export",
      label,
      value: t("web.dataExport.export.voided"),
      hint: t("web.dataExport.export.voidedHint"),
      action: startAction,
    };
  }

  const idleValue =
    scope.kind === "space"
      ? t("web.dataExport.export.idleSpace")
      : scope.kind === "personal"
        ? t("web.dataExport.export.idlePersonal")
        : t("web.dataExport.export.idleOrg");
  return {
    id: "export",
    label,
    value: idleValue,
    action: startAction,
  };
}

export function exportDialog({
  t,
  scope,
  ready,
}: {
  t: Translate;
  scope: ExportScope;
  ready: boolean;
}): ExportDialogData {
  const title =
    scope.kind === "space"
      ? t("web.dataExport.export.dialogTitleSpace", { name: scope.name })
      : scope.kind === "personal"
        ? t("web.dataExport.export.dialogTitlePersonal")
        : t("web.dataExport.export.dialogTitleOrg", { name: scope.name });
  const description =
    scope.kind === "space"
      ? t("web.dataExport.export.dialogDescriptionSpace")
      : scope.kind === "personal"
        ? t("web.dataExport.export.dialogDescriptionPersonal")
        : t("web.dataExport.export.dialogDescriptionOrg");
  return {
    intent: "export",
    title,
    description,
    children: ready ? (
      <>
        <p>{t("web.dataExport.export.dialogNote")}</p>
        <p>{t("web.dataExport.export.dialogReplaceNote")}</p>
      </>
    ) : (
      <p>{t("web.dataExport.export.dialogNote")}</p>
    ),
    label: t("web.dataExport.export.dialogConfirm"),
    cancelLabel: t("web.dataExport.export.dialogCancel"),
    backLabel: t("web.dataExport.page.backToExport"),
  };
}
