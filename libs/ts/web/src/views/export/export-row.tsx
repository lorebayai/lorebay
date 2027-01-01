"use client";

import { Button } from "@lorebay/ui/button";
import type { Formats } from "@lorebay/ui/format";
import { LtrValue } from "@lorebay/ui/ltr-value";
import type { Translate } from "@lorebay/ui/messages";
import { Notice } from "@lorebay/ui/notice";
import { SettingsRow } from "@lorebay/ui/settings-row";
import {
  Children,
  cloneElement,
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
  readonly sheetTitle?: string;
  readonly sheetValue?: ReactNode;
  readonly sheetHint?: ReactNode;
  readonly sheetAction?: ReactNode;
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
  shownNamespaceId?: string,
): string {
  const url = new URL(
    webBase.replace(/\/+$/u, "") +
      `/web/exports/${encodeURIComponent(exportId)}`,
  );
  url.searchParams.set("namespace", scope.namespaceId);
  if (scope.kind === "space") url.searchParams.set("space", scope.spaceId);
  if (shownNamespaceId) url.searchParams.set("shown", shownNamespaceId);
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

type ActionProps = {
  children?: ReactNode;
  variant?: "ghost";
  size?: "touch";
};

export function exportActions(
  action: ReactNode,
  stacked: boolean,
  compact: boolean,
): ReactNode {
  if (!isValidElement<ActionProps>(action)) return action;
  const many = action.type === Fragment;
  const items = many ? Children.toArray(action.props.children) : [action];
  // A phone's row actions are all text buttons.
  const shown = compact
    ? items.map((item) =>
        isValidElement<ActionProps>(item)
          ? cloneElement(item, { variant: "ghost", size: "touch" })
          : item,
      )
    : items;
  if (!many) return shown[0];
  return stacked && shown.length === 2 ? [shown[1], shown[0]] : shown;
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
      data-compact={compact ? "" : undefined}
      data-stacked-actions={stacked ? "" : undefined}
      variant="profile"
      stackValue
      label={row.label}
      value={row.value}
      hint={row.hint}
      action={
        showAction && row.action ? (
          <div className={css.rowActions}>
            {exportActions(row.action, stacked, compact)}
          </div>
        ) : undefined
      }
    />
  );
}

function hintWithAlert(
  t: Translate,
  baseHint: ReactNode,
  error?: string,
  conflict?: string,
  refreshError?: string,
): ReactNode {
  if (!error && !conflict && !refreshError) return baseHint;
  const notice = error ? (
    <bdi>{error}</bdi>
  ) : conflict ? (
    <>
      <bdi>{conflict}</bdi> {t("web.dataExport.export.conflictHint")}
    </>
  ) : undefined;
  return (
    <div className={css.exportHints}>
      <p>{baseHint}</p>
      {refreshError && <p>{refreshError}</p>}
      {notice && (
        <Notice
          role="alert"
          tone={error ? "danger" : "warning"}
          variant="tinted"
        >
          {notice}
        </Notice>
      )}
    </div>
  );
}

function sheetTitleFor(
  t: Translate,
  scope: ExportScope,
  phase: "idle" | "running" | "ready",
): string {
  switch (phase) {
    case "running":
      switch (scope.kind) {
        case "space":
          return t("web.dataExport.export.sheetTitleRunningSpace", {
            name: `\u2068${scope.name}\u2069`,
          });
        case "personal":
          return t("web.dataExport.export.sheetTitleRunningPersonal");
        case "org":
          return t("web.dataExport.export.sheetTitleRunningOrg", {
            name: `\u2068${scope.name}\u2069`,
          });
      }
    case "ready":
      switch (scope.kind) {
        case "space":
          return t("web.dataExport.export.sheetTitleReadySpace", {
            name: `\u2068${scope.name}\u2069`,
          });
        case "personal":
          return t("web.dataExport.export.sheetTitleReadyPersonal");
        case "org":
          return t("web.dataExport.export.sheetTitleReadyOrg", {
            name: `\u2068${scope.name}\u2069`,
          });
      }
    case "idle":
      switch (scope.kind) {
        case "space":
          return t("web.dataExport.export.sheetTitleIdleSpace", {
            name: `\u2068${scope.name}\u2069`,
          });
        case "personal":
          return t("web.dataExport.export.sheetTitleIdlePersonal");
        case "org":
          return t("web.dataExport.export.sheetTitleIdleOrg", {
            name: `\u2068${scope.name}\u2069`,
          });
      }
  }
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
  retrying = false,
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
  retrying?: boolean;
}): ExportRowData {
  const label = t("web.dataExport.export.label");
  const startActionFor = (variant: "secondary" | "ghost") => (
    <Button variant={variant} size="page-action" onClick={onStart}>
      {t(
        retrying
          ? "web.dataExport.export.retryAction"
          : "web.dataExport.export.action",
      )}
    </Button>
  );
  const startAction = startActionFor("secondary");
  const sheetStartAction = (
    <Button variant="primary" size="page-action" onClick={onStart}>
      {t(
        retrying
          ? "web.dataExport.export.retryAction"
          : "web.dataExport.export.sheetStart",
      )}
    </Button>
  );
  const expired = isExportExpired(record, now);
  const ready = record !== null && isExportReady(record, now);

  if (ready && downloadHref) {
    const size = record.size !== null ? fmt.size(record.size) : undefined;
    const date =
      record.expires_at !== null ? fmt.date(record.expires_at, now) : undefined;
    const time =
      record.expires_at !== null ? fmt.time(record.expires_at) : undefined;
    const ltr = (chunks: ReactNode) => <LtrValue>{chunks}</LtrValue>;
    const value =
      size && date && time
        ? t.rich("web.dataExport.export.readyWithSizeUntil", {
            size,
            date,
            time,
            ltr,
          })
        : size
          ? t.rich("web.dataExport.export.readyWithSize", { size, ltr })
          : date && time
            ? t.rich("web.dataExport.export.readyUntil", { date, time, ltr })
            : t("web.dataExport.export.ready");
    const sheetValue =
      size && date && time
        ? t.rich("web.dataExport.export.readySheetSizeUntil", {
            size,
            date,
            time,
            ltr,
          })
        : size
          ? t.rich("web.dataExport.export.readySheetSize", { size, ltr })
          : date && time
            ? t.rich("web.dataExport.export.readySheetUntil", {
                date,
                time,
                ltr,
              })
            : undefined;
    const downloadButton = (
      <Button
        variant={editing ? "secondary" : "primary"}
        size="page-action"
        render={<a href={downloadHref} />}
      >
        {t("web.dataExport.export.download")}
      </Button>
    );
    return {
      id: "export",
      label,
      sheetTitle: sheetTitleFor(t, scope, "ready"),
      value,
      sheetValue,
      hint: hintWithAlert(
        t,
        scope.kind === "personal" ? (
          <>
            {t("web.dataExport.export.personalContents")}{" "}
            {t("web.dataExport.export.readyHint")}
          </>
        ) : (
          t("web.dataExport.export.readyHint")
        ),
        error,
        conflict,
      ),
      sheetHint: hintWithAlert(
        t,
        t("web.dataExport.export.readyHint"),
        error,
        conflict,
      ),
      action: (
        <>
          {startActionFor(editing ? "ghost" : "secondary")}
          {downloadButton}
        </>
      ),
      sheetAction: (
        <>
          <Button
            variant={editing ? "ghost" : "secondary"}
            size="page-action"
            onClick={onStart}
          >
            {t(
              retrying
                ? "web.dataExport.export.retryAction"
                : "web.dataExport.export.sheetNewCopy",
            )}
          </Button>
          {downloadButton}
        </>
      ),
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
    const runningHint =
      scope.kind === "space"
        ? t("web.dataExport.export.runningHint")
        : t.rich("web.dataExport.export.runningStartedByYouHint", {
            date: fmt.date(record.started_at, now),
            time: fmt.time(record.started_at),
            ltr: (chunks) => <LtrValue>{chunks}</LtrValue>,
          });
    return {
      id: "export",
      label,
      sheetTitle: sheetTitleFor(t, scope, "running"),
      value: (
        <ExportProgressMeter
          done={progress?.done}
          total={progress?.total}
          label={progressText}
          meterLabel={t("web.dataExport.export.progressLabel")}
        />
      ),
      sheetValue: (
        <ExportProgressMeter
          variant="sheet"
          done={progress?.done}
          total={progress?.total}
          label={progressText}
          meterLabel={t("web.dataExport.export.progressLabel")}
        />
      ),
      hint: hintWithAlert(
        t,
        runningHint,
        error,
        conflict,
        pollError ? t("web.dataExport.export.refreshError") : undefined,
      ),
    };
  }

  if (expired) {
    return {
      id: "export",
      label,
      sheetTitle: sheetTitleFor(t, scope, "idle"),
      value: t("web.dataExport.export.expired"),
      hint: hintWithAlert(
        t,
        t("web.dataExport.export.expiredHint"),
        error,
        conflict,
      ),
      action: startAction,
      sheetAction: sheetStartAction,
    };
  }

  if (record?.state === "failed") {
    return {
      id: "export",
      label,
      sheetTitle: sheetTitleFor(t, scope, "idle"),
      value: t("web.dataExport.export.failed"),
      hint: hintWithAlert(
        t,
        t("web.dataExport.export.failedHint"),
        error,
        conflict,
      ),
      action: startAction,
      sheetAction: sheetStartAction,
    };
  }

  if (record?.state === "voided") {
    return {
      id: "export",
      label,
      sheetTitle: sheetTitleFor(t, scope, "idle"),
      value: t("web.dataExport.export.voided"),
      hint: hintWithAlert(
        t,
        t("web.dataExport.export.voidedHint"),
        error,
        conflict,
      ),
      action: startAction,
      sheetAction: sheetStartAction,
    };
  }

  if (error) {
    return {
      id: "export",
      label,
      sheetTitle: sheetTitleFor(t, scope, "idle"),
      value: <bdi>{error}</bdi>,
      action: startAction,
      sheetAction: sheetStartAction,
    };
  }

  if (conflict) {
    return {
      id: "export",
      label,
      sheetTitle: sheetTitleFor(t, scope, "idle"),
      value: <bdi>{conflict}</bdi>,
      hint: t("web.dataExport.export.conflictHint"),
      action: startAction,
      sheetAction: sheetStartAction,
    };
  }

  const idleValue =
    scope.kind === "space"
      ? t("web.dataExport.export.idleSpace")
      : scope.kind === "personal"
        ? t("web.dataExport.export.personalContents")
        : t("web.dataExport.export.idleOrg");
  return {
    id: "export",
    label,
    sheetTitle: sheetTitleFor(t, scope, "idle"),
    value: idleValue,
    action: startAction,
    sheetAction: sheetStartAction,
  };
}

export function exportDialog({
  t,
  scope,
  ready,
  retrying = false,
}: {
  t: Translate;
  scope: ExportScope;
  ready: boolean;
  retrying?: boolean;
}): ExportDialogData {
  if (retrying) {
    return {
      intent: "export",
      title: t("web.dataExport.export.retryTitle"),
      description: t("web.dataExport.export.retryDescription", {
        brand: t("brand"),
      }),
      children: null,
      label: t("web.dataExport.export.retryConfirm"),
      cancelLabel: t("web.dataExport.export.dialogCancel"),
      backLabel: t("web.dataExport.page.backToExport"),
    };
  }
  const title =
    scope.kind === "space"
      ? t("web.dataExport.export.dialogTitleSpace", {
          name: `\u2068${scope.name}\u2069`,
        })
      : scope.kind === "personal"
        ? t("web.dataExport.export.dialogTitlePersonal")
        : t("web.dataExport.export.dialogTitleOrg", {
            name: `\u2068${scope.name}\u2069`,
          });
  if (scope.kind === "personal") {
    return {
      intent: "export",
      title,
      description: t("web.dataExport.export.dialogNote"),
      children: ready ? (
        <p className={css.dialogNote}>
          {t("web.dataExport.export.dialogReplaceNote")}
        </p>
      ) : null,
      label: t("web.dataExport.export.dialogConfirm"),
      cancelLabel: t("web.dataExport.export.dialogCancel"),
      backLabel: t("web.dataExport.page.backToExport"),
    };
  }
  const description =
    scope.kind === "space"
      ? t("web.dataExport.export.dialogDescriptionSpace")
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
