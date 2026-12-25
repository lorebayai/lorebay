"use client";

import { useLocale, useTranslations } from "#translator";
import { useFormats } from "@lorebay/ui/format";
import { AuditActor } from "@lorebay/ui/audit-row";
import { DateRangePicker, type DateRangeValue } from "@lorebay/ui/date-picker";
import { Button } from "@lorebay/ui/button";
import { Delayed } from "@lorebay/ui/delayed";
import { EmptyState } from "@lorebay/ui/empty-state";
import { HarnessLogo } from "@lorebay/ui/harness-logo";
import { Link } from "@lorebay/ui/link";
import {
  Pagination,
  PaginationItem,
  PaginationList,
  PaginationNext,
  PaginationPrevious,
} from "@lorebay/ui/pagination";
import {
  PhoneSheet,
  PhoneSheetAction,
  PhoneSheetContent,
} from "@lorebay/ui/phone-sheet";
import { Skeleton } from "@lorebay/ui/skeleton";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import { useContext, useId, useRef, useState } from "react";
import { FrameWebBase } from "../../../shell/app-frame";
import { Choice } from "../../../shell/dialog-parts";
import {
  allowedRouteHref,
  type RouteNavigation,
} from "../../../shell/route-navigation";
import { OfflineNotice, PageListState } from "../../../shell/state-view";
import { FrameOfflineNotice } from "../../../shell/frame-offline-notice";
import {
  followPeopleLink,
  formatCount,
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
  if (!href)
    return target.kind === "object" && target.harness ? (
      <>
        {words}{" "}
        <HarnessLogo harness={peopleText(target.harness)} namedBy={words} />
      </>
    ) : (
      words
    );
  return (
    <Link
      className={styles.target}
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

export interface AuditLogPagerProps {
  page: AuditLogViewProps["page"];
  onPageChange: (page: number) => void;
  className?: string;
}

export function AuditLogPager({
  page,
  onPageChange,
  className,
}: AuditLogPagerProps) {
  const count = "count" in page ? page.count : undefined;
  const lastReachable = Math.max(
    page.number,
    "hasNext" in page ? page.number + Number(page.hasNext) : page.count,
  );
  if (lastReachable <= 1) return null;
  return (
    <Pagination
      className={className ?? styles.pager}
      aria-label="Audit log pages"
      labels={paginationLabels}
      page={page.number}
      pageCount={lastReachable}
      onPageChange={onPageChange}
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
  webBase,
  ...navigation
}: AuditLogViewProps) {
  const t = useTranslations();
  const locale = useLocale();
  const format = useFormats();
  const frameBase = useContext(FrameWebBase);
  const dateLabel = useId();
  const whoChoice = useRef<HTMLDivElement>(null);
  const filterButton = useRef<HTMLButtonElement>(null);
  const [filtersOpen, setFiltersOpen] = useState(false);
  const options = auditChoices(events, format.compare);
  const visible = newestAuditEvents(events);
  const range = filters.range ?? { from: null, to: today, preset: "all-time" };
  const rangeChanged = Boolean(
    filters.range &&
    (range.from !== null || range.to !== today || range.preset !== "all-time"),
  );
  const narrowed = Boolean(
    filters.person || filters.kind || filters.actor || rangeChanged,
  );
  const activeFilterCount =
    Number(Boolean(filters.person)) +
    Number(Boolean(filters.kind)) +
    Number(Boolean(filters.actor)) +
    Number(rangeChanged);
  const ready = availability === "ready" || availability === "stale";
  const privateCount = hidden && hidden.events > 0 && (
    <p className={styles.hiddenEvents}>
      <bdi>
        {t("web.audit.hidden.events", {
          events: hidden.events,
          spaces: hidden.private_spaces,
        })}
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
                focusFilters();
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

  function focusFilters() {
    if (phone) filterButton.current?.focus();
    else whoChoice.current?.querySelector<HTMLButtonElement>("button")?.focus();
  }

  function filterFields(inSheet: boolean) {
    return (
      <>
        <div
          className={inSheet ? styles.sheetField : styles.choice}
          ref={inSheet ? undefined : whoChoice}
        >
          <Choice
            label="Who"
            named
            phone={phone}
            search="Find a person"
            value={filters.person ?? ""}
            choices={filterChoices(
              "Anyone",
              filters.person,
              who
                ? [...who].sort((a, b) => format.compare(a.label, b.label))
                : options.who,
            )}
            onChange={(person) => {
              onFiltersChange({ ...filters, person: person || undefined });
            }}
          />
        </div>
        <div className={inSheet ? styles.sheetField : styles.choice}>
          <Choice
            label="What"
            named
            phone={phone}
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
        <div className={inSheet ? styles.sheetField : styles.choice}>
          <Choice
            label="Actor"
            phone={phone}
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
          className={inSheet ? styles.sheetRange : undefined}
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
      </>
    );
  }

  return (
    <section
      className={styles.log}
      aria-label="Audit log"
      data-phone={phone || undefined}
    >
      {availability === "stale" ? (
        <OfflineNotice onRetry={onRetry} />
      ) : (
        <FrameOfflineNotice />
      )}
      <div
        className={styles.filters}
        role="group"
        aria-label="Audit log filters"
      >
        {phone ? (
          <Button
            ref={filterButton}
            className={styles.filterButton}
            type="button"
            variant="secondary"
            size="touch"
            onClick={() => {
              setFiltersOpen(true);
            }}
          >
            {activeFilterCount > 0
              ? `Filters · ${String(activeFilterCount)}`
              : "Filters"}
          </Button>
        ) : (
          filterFields(false)
        )}
      </div>
      {phone && (
        <PhoneSheet open={filtersOpen} onOpenChange={setFiltersOpen}>
          <PhoneSheetContent
            title="Filter the audit log"
            finalFocus={() => filterButton.current}
          >
            <div className={styles.sheetBody}>
              <div className={styles.sheetFilters}>{filterFields(true)}</div>
              <PhoneSheetAction variant="primary">Done</PhoneSheetAction>
            </div>
          </PhoneSheetContent>
        </PhoneSheet>
      )}
      {availability === "loading" && <EventsLoading />}
      {availability === "failed" && (
        <PageListState
          pose="error"
          title="The audit log couldn’t load"
          line="Try again to see who did what."
          action={{
            label: "Try again",
            onClick: () => {
              focusFilters();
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
                {auditDate(event.occurred_at, today, locale)}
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
      {ready && !phone && (
        <AuditLogPager page={page} onPageChange={onPageChange} />
      )}
    </section>
  );
}
