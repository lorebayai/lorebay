"use client";

import { useTranslations } from "#translator";
import { Dock } from "@lorebay/ui/dock";
import { useFormats } from "@lorebay/ui/format";
import { useMedia } from "@lorebay/ui/goal-live-road";
import { useRouter } from "next/navigation";
import { useContext, useMemo } from "react";

import { matchRoute, routes } from "../../routes";
import { FrameWebBase, PhoneWorkspaceFooter } from "../../shell/app-frame";
import { FrameContext } from "../../shell/frame-context";
import { settingsCompactViewport } from "../../shell/settings-frame";
import { SettingsSection } from "../../shell/settings-section";
import { useAppNavigate, useAppRefresh } from "../../shell/navigation";
import styles from "../../views/people/audit-log/audit-log-view.module.css";
import { AuditLogExport } from "../../views/people/audit-log/audit-log-export";
import {
  AuditLogPager,
  AuditLogView,
} from "../../views/people/audit-log/audit-log-view";
import type {
  AuditEvent,
  AuditFilterChoice,
  AuditFilters,
  AuditHidden,
} from "../../views/people/audit-log/model";
import type {
  MembersAvailability,
  PeopleNamespace,
} from "../../views/people/members/model";
import {
  auditChange,
  auditFilters,
  auditSearch,
  type AuditQuery,
} from "./audit-query";
import { auditKinds } from "./audit-words";
import { useAddressQuery } from "./use-address-query";

function saveCsvBlob(blob: Blob) {
  const href = URL.createObjectURL(blob);
  const link = document.createElement("a");
  link.href = href;
  link.download = "audit-log.csv";
  document.body.append(link);
  link.click();
  link.remove();
  window.setTimeout(() => {
    URL.revokeObjectURL(href);
  }, 1000);
}

export function AuditLogClient({
  namespace,
  reader,
  released,
  permissions,
  restrictedTo,
  spaces,
  webBase,
  events,
  hidden,
  query,
  hasNext,
  who,
  today: readDay,
  availability,
  onRetry,
}: {
  namespace: PeopleNamespace;
  reader?: string;
  released: readonly string[];
  permissions: readonly string[];
  restrictedTo: readonly string[] | null;
  spaces: readonly { id: string; href: string; lead?: boolean }[];
  webBase: string;
  events: readonly AuditEvent[];
  hidden?: AuditHidden;
  query: AuditQuery;
  hasNext: boolean;
  who: readonly AuditFilterChoice[];
  today?: string;
  availability?: MembersAvailability;
  onRetry?: () => void;
}) {
  const t = useTranslations();
  const format = useFormats();
  const router = useRouter();
  const navigate = useAppNavigate();
  const phone = useMedia(settingsCompactViewport);
  const [shown, changeQuery] = useAddressQuery(query, auditSearch);
  const today = readDay ?? format.isoDay(new Date());
  const filters = useMemo(() => auditFilters(shown, today), [shown, today]);
  const ready =
    availability === undefined ||
    availability === "ready" ||
    availability === "stale";
  const hasEvents = events.length > 0;
  const releasedSet = new Set(released);
  const permissionsSet = new Set(permissions);

  function handleFiltersChange(next: AuditFilters) {
    changeQuery({ ...auditChange(next), page: 1 });
  }

  async function handleExport(nextFilters: AuditFilters) {
    if (!ready) throw new Error("Audit export requires a loaded log");
    const params = auditSearch({ ...auditChange(nextFilters), page: 1 });
    params.set("namespace", namespace.id);
    const endpoint = new URL(
      `${webBase.replace(/\/+$/u, "")}/web/audit-events`,
      window.location.origin,
    );
    endpoint.search = params.toString();

    const response = await fetch(endpoint, { cache: "no-store" });
    if (response.status === 403) {
      const body = (await response.json().catch(() => null)) as {
        detail?: unknown;
      } | null;
      return typeof body?.detail === "string" && body.detail
        ? { refusal: body.detail }
        : { organization: namespace.name };
    }
    if (!response.ok)
      throw new Error(`Audit export failed (${String(response.status)})`);

    // Await the entire CSV stream before writing so a dropped connection leaves no partial file.
    const blob = await response.blob();
    saveCsvBlob(blob);
    router.refresh();
    return undefined;
  }

  const showPager = ready && (shown.page > 1 || hasNext);
  const showExport = ready && hasEvents;
  const showPhoneDock = phone && (showPager || showExport);

  return (
    <SettingsSection
      title={t("web.audit.auditLogClient.auditLog")}
      headerAction={({ compact }) =>
        ready &&
        !compact && <AuditLogExport filters={filters} onExport={handleExport} />
      }
    >
      <AuditLogView
        namespace={namespace}
        reader={reader}
        released={releasedSet}
        permissions={permissionsSet}
        restrictedTo={restrictedTo}
        spaces={spaces}
        webBase={webBase}
        onNavigate={navigate}
        phone={phone}
        events={events}
        hidden={hidden}
        filters={filters}
        onFiltersChange={handleFiltersChange}
        who={who}
        what={auditKinds(t)}
        today={today}
        page={{ number: shown.page, hasNext }}
        onPageChange={(nextPage) => {
          changeQuery({ page: nextPage });
        }}
        availability={availability}
        onRetry={onRetry}
      />
      {showPhoneDock && (
        <PhoneWorkspaceFooter>
          <div className={styles.workspaceDock}>
            <Dock
              variant="workspace"
              label={t("web.audit.auditLogClient.auditLogActions")}
            >
              {showPager && (
                <AuditLogPager
                  page={{ number: shown.page, hasNext }}
                  onPageChange={(nextPage) => {
                    changeQuery({ page: nextPage });
                  }}
                />
              )}
              {showExport && (
                <AuditLogExport filters={filters} onExport={handleExport} />
              )}
            </Dock>
          </div>
        </PhoneWorkspaceFooter>
      )}
    </SettingsSection>
  );
}

export function AuditLogFailure({
  query,
  today,
}: {
  query: AuditQuery;
  today?: string;
}) {
  const context = useContext(FrameContext);
  const webBase = useContext(FrameWebBase);
  const refresh = useAppRefresh();
  const match = context
    ? matchRoute(context.path, context.frame.pageRoutes ?? routes)
    : undefined;
  const slug = match?.params.namespace ?? "";
  const name = context?.frame.namespace.name ?? "";
  return (
    <AuditLogClient
      namespace={{ id: slug, slug, name }}
      released={[...(context?.frame.released ?? [])]}
      permissions={[]}
      restrictedTo={
        context?.frame.restrictedTo ? [...context.frame.restrictedTo] : null
      }
      spaces={context?.frame.spaces ?? []}
      webBase={webBase}
      events={[]}
      query={query}
      hasNext={false}
      who={[]}
      today={today}
      availability="failed"
      onRetry={refresh}
    />
  );
}
