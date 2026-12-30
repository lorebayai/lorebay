"use client";

import { useTranslations } from "#translator";
import { useFormats } from "@lorebay/ui/format";
import { useMedia } from "@lorebay/ui/goal-live-road";
import type { LoadMoreState } from "@lorebay/ui/load-more";
import { useRouter } from "next/navigation";
import { useContext, useMemo, useRef, useState, type ReactNode } from "react";

import { matchRoute, routes } from "../../routes";
import { FrameWebBase } from "../../shell/app-frame";
import { FrameContext } from "../../shell/frame-context";
import { useAppNavigate, useAppRefresh } from "../../shell/navigation";
import { settingsCompactViewport } from "../../shell/settings-frame";
import { SettingsSection } from "../../shell/settings-section";
import { auditKinds } from "../../views/people/audit-log/audit-words";
import { AuditLogView } from "../../views/people/audit-log/audit-log-view";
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

type CursorPageState = {
  paginationKey: string;
  extraItems: readonly AuditEvent[];
  cursor: string | null;
  loadState: LoadMoreState;
  loadedMore: boolean;
};

type JsonAuditResponse = {
  items: AuditEvent[];
  next_cursor: string | null;
};

function mergeUnique(
  current: readonly AuditEvent[],
  incoming: readonly AuditEvent[],
): AuditEvent[] {
  const seen = new Set(current.map((event) => event.event_id));
  const merged = [...current];
  for (const event of incoming) {
    if (!seen.has(event.event_id)) {
      seen.add(event.event_id);
      merged.push(event);
    }
  }
  return merged;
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
  nextCursor,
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
  nextCursor: string | null;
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
  const committedFilters = useMemo(
    () => auditFilters(query, today),
    [query, today],
  );
  const ready =
    availability === undefined ||
    availability === "ready" ||
    availability === "stale";
  const releasedSet = new Set(released);
  const permissionsSet = new Set(permissions);
  const queryKey = auditSearch(query).toString();
  const shownKey = auditSearch(shown).toString();
  const paginationKey = `${queryKey}|${events.map((e) => e.event_id).join(",")}|${nextCursor ?? ""}`;
  const initialPage: CursorPageState = {
    paginationKey,
    extraItems: [],
    cursor: nextCursor,
    loadState: nextCursor ? "more" : "end",
    loadedMore: false,
  };
  const [pageState, setPageState] = useState<CursorPageState>(initialPage);
  const activePage =
    pageState.paginationKey === paginationKey ? pageState : initialPage;
  const activeItems = useMemo(
    () => mergeUnique(events, activePage.extraItems),
    [events, activePage.extraItems],
  );
  const generationRef = useRef(0);
  const abortRef = useRef<AbortController | null>(null);

  if (pageState.paginationKey !== paginationKey) {
    setPageState(initialPage);
  }

  function handleFiltersChange(next: AuditFilters) {
    const cancelled = abortRef.current !== null;
    generationRef.current += 1;
    abortRef.current?.abort();
    abortRef.current = null;
    if (cancelled) {
      setPageState((prior) =>
        prior.loadState === "loading"
          ? { ...prior, loadState: prior.cursor ? "more" : "end" }
          : prior,
      );
    }
    changeQuery(auditChange(next));
  }

  async function handleLoadMore() {
    if (
      shownKey !== queryKey ||
      !activePage.cursor ||
      activePage.loadState === "loading"
    )
      return;
    const cursor = activePage.cursor;
    const generation = generationRef.current + 1;
    generationRef.current = generation;
    abortRef.current?.abort();
    const controller = new AbortController();
    abortRef.current = controller;

    setPageState((prior) => ({
      ...(prior.paginationKey === paginationKey ? prior : initialPage),
      loadState: "loading",
    }));

    const params = auditSearch(query);
    if (
      query.range &&
      committedFilters.range &&
      committedFilters.range.preset !== "all-time"
    ) {
      // Pin resolved calendar days for relative presets so cursor fetches stay valid across local midnight.
      params.delete("range");
      if (committedFilters.range.from) {
        params.set("from", committedFilters.range.from);
      }
      params.set("to", committedFilters.range.to);
    }
    params.set("namespace", namespace.id);
    params.set("cursor", cursor);
    const endpoint = new URL(
      `${webBase.replace(/\/+$/u, "")}/web/audit-events`,
      window.location.origin,
    );
    endpoint.search = params.toString();

    try {
      const response = await fetch(endpoint, {
        cache: "no-store",
        headers: { Accept: "application/json" },
        signal: controller.signal,
      });
      if (generation !== generationRef.current) return;
      if (response.status === 401) {
        router.refresh();
        setPageState((prior) => ({
          ...(prior.paginationKey === paginationKey ? prior : initialPage),
          loadState: "failed",
        }));
        return;
      }
      if (!response.ok) {
        throw new Error(`Audit load failed (${String(response.status)})`);
      }
      const body = (await response.json()) as JsonAuditResponse;
      if (generation !== generationRef.current) return;
      const next = body.next_cursor ?? null;
      setPageState((prior) => {
        const base =
          prior.paginationKey === paginationKey ? prior : initialPage;
        return {
          paginationKey,
          extraItems: mergeUnique(base.extraItems, body.items),
          cursor: next,
          loadState: next ? "more" : "end",
          loadedMore: true,
        };
      });
    } catch {
      if (generation !== generationRef.current || controller.signal.aborted) {
        return;
      }
      setPageState((prior) => ({
        ...(prior.paginationKey === paginationKey ? prior : initialPage),
        loadState: "failed",
      }));
    } finally {
      if (abortRef.current === controller) abortRef.current = null;
    }
  }

  async function handleExport(nextFilters: AuditFilters) {
    if (!ready) throw new Error("Audit export requires a loaded log");
    const params = auditSearch({ ...auditChange(nextFilters) });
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
    if (!response.ok) {
      throw new Error(`Audit export failed (${String(response.status)})`);
    }

    // Await the entire CSV stream before writing so a dropped connection leaves no partial file.
    const blob = await response.blob();
    saveCsvBlob(blob);
    router.refresh();
    return undefined;
  }

  function renderFrame(
    body: ReactNode,
    headerAction: ReactNode,
    options?: { hideHeading?: boolean },
  ) {
    return (
      <SettingsSection
        width="list"
        title={t("web.audit.auditLogClient.auditLog")}
        headerAction={headerAction}
        hideHeading={options?.hideHeading}
      >
        {body}
      </SettingsSection>
    );
  }

  const showLoadMoreEnd =
    activePage.loadedMore && activePage.loadState === "end";

  return (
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
      events={activeItems}
      hidden={hidden}
      filters={filters}
      onFiltersChange={handleFiltersChange}
      who={who}
      what={auditKinds(t)}
      today={today}
      hasMore={Boolean(activePage.cursor)}
      loadMoreState={
        activePage.loadState === "end" && !showLoadMoreEnd
          ? undefined
          : activePage.loadState
      }
      onLoadMore={() => {
        void handleLoadMore();
      }}
      onExport={handleExport}
      availability={availability}
      onRetry={onRetry}
      renderFrame={renderFrame}
    />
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
      namespace={{ id: context?.frame.namespace.id ?? slug, slug, name }}
      released={[...(context?.frame.released ?? [])]}
      permissions={[]}
      restrictedTo={
        context?.frame.restrictedTo ? [...context.frame.restrictedTo] : null
      }
      spaces={context?.frame.spaces ?? []}
      webBase={webBase}
      events={[]}
      query={query}
      nextCursor={null}
      who={[]}
      today={today}
      availability="failed"
      onRetry={refresh}
    />
  );
}
