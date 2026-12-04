"use client";

import { AuditActor } from "@lorebay/ui/audit-row";
import { Button } from "@lorebay/ui/button";
import { DateRangePicker, type DateRangeValue } from "@lorebay/ui/date-picker";
import {
  Pagination,
  PaginationItem,
  PaginationList,
  PaginationNext,
  PaginationPrevious,
} from "@lorebay/ui/pagination";
import { Icon } from "@lorebay/ui/icon";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import { Monitor } from "lucide-react";
import { useId } from "react";
import { Choice } from "../../../shell/dialog-parts";
import {
  counted,
  followPeopleLink,
  formatCount,
  peopleHref,
  peopleText,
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
} from "./model";
import styles from "./audit-log-view.module.css";

export interface AuditLogViewProps extends PeopleNavigation {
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
  onExport: (filters: AuditFilters) => void;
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
      ? [{ value, label: "Current filter" }]
      : []),
  ];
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
  onExport,
  canReadSettings,
  onBack,
  ...navigation
}: AuditLogViewProps) {
  const heading = useId();
  const dateLabel = useId();
  if (phone) {
    const back =
      canReadSettings &&
      peopleHref(
        "namespace_settings",
        { namespace: namespace.slug },
        navigation,
      );
    const backLabel = `Back to ${peopleText(namespace.name)} settings`;
    return (
      <div className={styles.handoff} data-slot="settings-handoff">
        <div className={styles.handoffMessage}>
          <Icon icon={Monitor} className={styles.handoffMark} />
          <p>Open the audit log on a computer.</p>
        </div>
        {back &&
          (onBack ? (
            <Button size="page-action" variant="primary" onClick={onBack}>
              {backLabel}
            </Button>
          ) : (
            <Button
              size="page-action"
              variant="primary"
              render={<a href={back} />}
              onClick={(event) => {
                followPeopleLink(event, back, navigation.onNavigate);
              }}
            >
              {backLabel}
            </Button>
          ))}
      </div>
    );
  }

  const count = "count" in page ? page.count : undefined;
  const lastReachable =
    "hasNext" in page ? page.number + Number(page.hasNext) : page.count;
  const options = auditChoices(events);
  const visible = newestAuditEvents(events);
  const range = filters.range ?? { from: null, to: today, preset: "all-time" };
  return (
    <section className={styles.log} aria-labelledby={heading}>
      <header className={styles.header}>
        <h2 id={heading}>Audit log</h2>
        <Button
          type="button"
          variant="secondary"
          onClick={() => {
            onExport(filters);
          }}
        >
          Export CSV
        </Button>
      </header>
      <div
        className={styles.filters}
        role="group"
        aria-label="Audit log filters"
      >
        <div className={styles.choice}>
          <Choice
            label="Who"
            value={filters.person ?? ""}
            choices={filterChoices(
              "Who: Anyone",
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
            value={filters.kind ?? ""}
            choices={filterChoices(
              "What: Any change",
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
      {visible.length > 0 && (
        <ol className={styles.events} aria-label="Audit events">
          {visible.map((event) => (
            <li className={styles.event} key={event.event_id}>
              <time dateTime={event.occurred_at}>
                {auditDate(event.occurred_at)}
              </time>
              <div className={styles.summary}>
                <AuditActor actor={auditActor(event.actor)} />
                <span>
                  {peopleText(event.action)}
                  {event.target && ` · ${auditTarget(event.target)}`}
                </span>
              </div>
            </li>
          ))}
        </ol>
      )}
      {hidden && hidden.events > 0 ? (
        <p className={styles.hiddenEvents}>
          {counted(hidden.events, "event")} in{" "}
          {counted(hidden.private_spaces, "private space")}
        </p>
      ) : (
        visible.length === 0 && (
          <p className={styles.hiddenEvents} role="status">
            No audit events
          </p>
        )
      )}
      {lastReachable > 1 && (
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
                {count === undefined
                  ? `Page ${formatCount.format(page)}`
                  : `${formatCount.format(page)} of ${formatCount.format(count)}`}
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
