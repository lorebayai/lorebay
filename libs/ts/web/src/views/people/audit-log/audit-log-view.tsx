"use client";

import { AuditActor } from "@lorebay/ui/audit-row";
import { DateRangePicker, type DateRangeValue } from "@lorebay/ui/date-picker";
import { Button } from "@lorebay/ui/button";
import { Delayed } from "@lorebay/ui/delayed";
import { EmptyState } from "@lorebay/ui/empty-state";
import { Link } from "@lorebay/ui/link";
import {
  Pagination,
  PaginationItem,
  PaginationList,
  PaginationNext,
  PaginationPrevious,
} from "@lorebay/ui/pagination";
import { SettingsHandoff } from "@lorebay/ui/settings-layout";
import { Skeleton } from "@lorebay/ui/skeleton";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import { Monitor } from "lucide-react";
import { useContext, useId, useRef } from "react";
import { FrameWebBase } from "../../../shell/app-frame";
import { Choice } from "../../../shell/dialog-parts";
import {
  allowedRouteHref,
  followRouteLink,
  type RouteNavigation,
} from "../../../shell/route-navigation";
import { OfflineNotice, PageListState } from "../../../shell/state-view";
import {
  counted,
  followPeopleLink,
  formatCount,
  peopleHref,
  peopleText,
  type MembersAvailability,
  type PeopleNamespace,
  type PeopleNavigation,
} from "../members/model";
import {
  auditActor,
  auditChoices,
  auditDate,
  auditTarget,
  newestAuditEvents,
  type AuditEvent,
  type AuditFilterChoice,
  type AuditFilters,
  type AuditHidden,
  type AuditTarget,
} from "./model";
import styles from "./audit-log-view.module.css";

export interface AuditLogViewProps
  extends PeopleNavigation, Pick<RouteNavigation, "permissions" | "spaces"> {
  namespace: PeopleNamespace;
  phone?: boolean;
  /** The authorized page and aggregate after the caller applies filters and then the cursor. */
  events: readonly AuditEvent[];
  hidden?: AuditHidden;
  filters: AuditFilters;
  onFiltersChange: (filters: AuditFilters) => void;
  /** Authorized choices across pages. Defaults to the choices on the supplied page. */
  who?: readonly AuditFilterChoice[];
  /** Authorized choices across pages. Defaults to the choices on the supplied page. */
  what?: readonly AuditFilterChoice[];
  today: DateRangeValue["to"];
  page: { number: number } & ({ count: number } | { hasNext: boolean });
  onPageChange: (page: number) => void;
  /** Loading and failed replace the events, so pass them only while none are at hand. */
  availability?: MembersAvailability;
  onRetry?: () => void;
  /** Whether the reader may read the org settings index. */
  canReadSettings: boolean;
  /** Opens the eligible settings index in the current layout. */
  onBack?: () => void;
}

const paginationLabels = {
  previous: "Previous",
  previousPage: "Previous audit log page",
  next: "Next",
  nextPage: "Next audit log page",
  page: (page: string) => `Audit log page ${page}`,
  range: () => null,
};

function filterChoices(
  any: string,
  value: string | undefined,
  choices: readonly AuditFilterChoice[],
) {
  return [
    { value: "", label: any },
    ...choices.map(({ value, label }) => ({ value, label: peopleText(label) })),
    ...(value && !choices.some((choice) => choice.value === value)
      ? [{ value, label: peopleText(value) }]
      : []),
  ];
}

function EventTarget({
  target,
  base,
  navigation,
}: {
  target: AuditTarget;
  base: string;
  navigation: RouteNavigation;
}) {
  const href = allowedRouteHref(base, navigation, target.href);
  const words = auditTarget(target);
  if (!href) return words;
  return (
    <Link
      variant="prose"
      href={href}
      onClick={(event) => {
        followPeopleLink(event, href, navigation.onNavigate);
      }}
    >
      {words}
    </Link>
  );
}

export function EventsLoading() {
  return (
    <div role="status">
      <Delayed className={styles.events}>
        <VisuallyHidden>Loading audit events…</VisuallyHidden>
        {[1, 2, 3, 4].map((row) => (
          <div className={styles.event} key={row}>
            <Skeleton className={styles.loadingTime} />
            <div className={styles.loadingActor}>
              <Skeleton shape="circle" className={styles.loadingMark} />
              <Skeleton className={styles.loadingWords} />
            </div>
          </div>
        ))}
      </Delayed>
    </div>
  );
}

export function AuditLogView({
  namespace,
  phone,
  events,
  hidden,
  filters,
  onFiltersChange,
  who,
  what,
  today,
  page,
  onPageChange,
  availability = "ready",
  onRetry,
  canReadSettings,
  onBack,
  webBase,
  ...navigation
}: AuditLogViewProps) {
  const frameBase = useContext(FrameWebBase);
  const dateLabel = useId();
  const whoChoice = useRef<HTMLDivElement>(null);
  if (phone) {
    const back =
      canReadSettings &&
      peopleHref(
        "namespace_settings",
        { namespace: namespace.slug },
        { ...navigation, webBase: webBase ?? frameBase },
      );
    return (
      <SettingsHandoff
        icon={Monitor}
        message="Open the audit log on a computer."
        backLabel={
          back ? `Back to ${peopleText(namespace.name)} settings` : undefined
        }
        backHref={back && !onBack ? back : undefined}
        onBack={(event) => {
          if (onBack) onBack();
          else if (back) followRouteLink(event, back, navigation.onNavigate);
        }}
      />
    );
  }

  const count = "count" in page ? page.count : undefined;
  const lastReachable = Math.max(
    page.number,
    "hasNext" in page ? page.number + Number(page.hasNext) : page.count,
  );
  const options = auditChoices(events);
  const visible = newestAuditEvents(events);
  const range = filters.range ?? { from: null, to: today, preset: "all-time" };
  const narrowed = Boolean(
    filters.person ||
    filters.kind ||
    filters.actor ||
    (filters.range &&
      (range.from !== null ||
        range.to !== today ||
        range.preset !== "all-time")),
  );
  const ready = availability === "ready" || availability === "stale";
  const privateCount = hidden && hidden.events > 0 && (
    <p className={styles.hiddenEvents}>
      <bdi>
        {counted(hidden.events, "event")} in{" "}
        {counted(hidden.private_spaces, "private space")}
      </bdi>
    </p>
  );
  const after =
    visible.length > 0 ? (
      privateCount
    ) : page.number > 1 || privateCount ? (
      <div className={styles.log} role="status">
        {page.number > 1 && (
          <p className={styles.hiddenEvents}>No events on this page</p>
        )}
        {privateCount}
      </div>
    ) : narrowed ? (
      <div role="status">
        <EmptyState
          reason="filtered"
          placement="inline"
          headingLevel={2}
          title="No match"
          action={
            <Button
              variant="secondary"
              size="sm"
              onClick={() => {
                whoChoice.current?.querySelector("button")?.focus();
                onFiltersChange({});
              }}
            >
              Clear
            </Button>
          }
          description={null}
        />
      </div>
    ) : (
      <div role="status">
        <PageListState
          title="No events yet"
          line="Changes people and agents make here show up with who made them."
        />
      </div>
    );
  return (
    <section className={styles.log} aria-label="Audit log">
      {availability === "stale" && <OfflineNotice onRetry={onRetry} />}
      <div
        className={styles.filters}
        role="group"
        aria-label="Audit log filters"
      >
        <div className={styles.choice} ref={whoChoice}>
          <Choice
            label="Who"
            named
            search="Find a person"
            value={filters.person ?? ""}
            choices={filterChoices(
              "Anyone",
              filters.person,
              who ?? options.who,
            )}
            onChange={(person) => {
              onFiltersChange({ ...filters, person: person || undefined });
            }}
          />
        </div>
        <div className={styles.choice}>
          <Choice
            label="What"
            named
            search="Find a change"
            value={filters.kind ?? ""}
            choices={filterChoices(
              "Any change",
              filters.kind,
              what ?? options.what,
            )}
            onChange={(kind) => {
              onFiltersChange({ ...filters, kind: kind || undefined });
            }}
          />
        </div>
        <div className={styles.choice}>
          <Choice
            label="Actor"
            value={filters.actor ?? "all"}
            choices={[
              { value: "all", label: "People and agents" },
              { value: "people", label: "People" },
              { value: "agents", label: "Agents" },
            ]}
            onChange={(actor) => {
              onFiltersChange({
                ...filters,
                actor: actor === "all" ? undefined : actor,
              });
            }}
          />
        </div>
        <VisuallyHidden id={dateLabel}>Date range</VisuallyHidden>
        <DateRangePicker
          labelId={dateLabel}
          today={today}
          value={range}
          onValueChange={(range) => {
            onFiltersChange({
              ...filters,
              range: range.preset === "all-time" ? undefined : range,
            });
          }}
        />
      </div>
      {availability === "loading" && <EventsLoading />}
      {availability === "failed" && (
        <PageListState
          pose="error"
          title="The audit log couldn’t load"
          line="Try again to see who did what."
          action={{
            label: "Try again",
            onClick: () => {
              whoChoice.current?.querySelector("button")?.focus();
              if (onRetry) onRetry();
              else window.location.reload();
            },
          }}
        />
      )}
      {ready && visible.length > 0 && (
        <ol className={styles.events} aria-label="Audit events">
          {visible.map((event) => (
            <li className={styles.event} key={event.event_id}>
              <time dateTime={event.occurred_at}>
                {auditDate(event.occurred_at, today)}
              </time>
              <AuditActor actor={auditActor(event.actor)}>
                {`\u00a0· ${peopleText(event.action)}`}
                {event.target && (
                  <>
                    {"\u00a0· "}
                    <EventTarget
                      target={event.target}
                      base={webBase ?? frameBase}
                      navigation={{ ...navigation, namespace: namespace.slug }}
                    />
                  </>
                )}
              </AuditActor>
            </li>
          ))}
        </ol>
      )}
      {ready && after}
      {ready && lastReachable > 1 && (
        <Pagination
          className={styles.pager}
          aria-label="Audit log pages"
          labels={paginationLabels}
          page={page.number}
          pageCount={lastReachable}
          onPageChange={(next) => {
            onPageChange(next);
          }}
        >
          {({ page }) => (
            <PaginationList className={styles.pageSteps}>
              <PaginationItem>
                <PaginationPrevious
                  label={paginationLabels.previous}
                  aria-label={paginationLabels.previousPage}
                />
              </PaginationItem>
              <li className={styles.pageCount} aria-live="polite">
                <bdi>
                  {count === undefined || count < page
                    ? `Page ${formatCount.format(page)}`
                    : `${formatCount.format(page)} of ${formatCount.format(count)}`}
                </bdi>
              </li>
              <PaginationItem>
                <PaginationNext
                  label={paginationLabels.next}
                  aria-label={paginationLabels.nextPage}
                />
              </PaginationItem>
            </PaginationList>
          )}
        </Pagination>
      )}
    </section>
  );
}
