"use client";

import type { Translate } from "@lorebay/ui/messages";
import { useTranslations } from "#translator";
import { useFormats } from "@lorebay/ui/format";
import {
  AuditRow,
  AuditRowGroup,
  type AuditDetail,
} from "@lorebay/ui/audit-row";
import { Button } from "@lorebay/ui/button";
import {
  DateRangePicker,
  rangeLabel,
  type DateRangeValue,
} from "@lorebay/ui/date-picker";
import { Delayed } from "@lorebay/ui/delayed";
import { DrawerClose } from "@lorebay/ui/drawer";
import { EmptyState } from "@lorebay/ui/empty-state";
import { Icon } from "@lorebay/ui/icon";
import { IconButton } from "@lorebay/ui/icon-button";
import { Link } from "@lorebay/ui/link";
import { LoadMore, type LoadMoreState } from "@lorebay/ui/load-more";
import { Menu, MenuContent, MenuItem, MenuTrigger } from "@lorebay/ui/menu";
import type { WriteOutcome } from "@lorebay/ui/outcome-line";
import { OutcomeLine } from "@lorebay/ui/outcome-line";
import { PhoneSheet, PhoneSheetContent } from "@lorebay/ui/phone-sheet";
import { Popover, PopoverContent, PopoverTrigger } from "@lorebay/ui/popover";
import { SettingsRow, SettingsRows } from "@lorebay/ui/settings-row";
import { Skeleton } from "@lorebay/ui/skeleton";
import { SettingsTray } from "@lorebay/ui/tray";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import { ArrowLeft, Ellipsis, ListFilter, Lock } from "lucide-react";
import {
  useContext,
  useEffect,
  useId,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { FrameWebBase } from "../../../shell/app-frame";
import { Choice } from "../../../shell/dialog-parts";
import { FrameOfflineNotice } from "../../../shell/frame-offline-notice";
import {
  allowedRouteHref,
  sceneRouteHref,
  type RouteNavigation,
} from "../../../shell/route-navigation";
import { OfflineNotice, PageListState } from "../../../shell/state-view";
import {
  followPeopleLink,
  peopleText,
  type MembersAvailability,
  type PeopleNamespace,
  type PeopleNavigation,
} from "../members/model";
import {
  AuditLogExport,
  useAuditExport,
  type AuditLogExportProps,
} from "./audit-log-export";
import { auditSentenceKey } from "./audit-words";
import {
  auditActor,
  auditActorSentenceName,
  auditDate,
  auditTargetSentenceName,
  auditTime,
  groupAuditEventsByDay,
  newestAuditEvents,
  personName,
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
  reader?: string;
  phone?: boolean;
  events: readonly AuditEvent[];
  hidden?: AuditHidden;
  filters: AuditFilters;
  onFiltersChange: (filters: AuditFilters) => void;
  who?: readonly AuditFilterChoice[];
  what?: readonly AuditFilterChoice[];
  today: DateRangeValue["to"];
  hasMore?: boolean;
  loadMoreState?: LoadMoreState;
  onLoadMore?: () => void;
  onExport?: AuditLogExportProps["onExport"];
  initialExportOutcome?: WriteOutcome;
  availability?: MembersAvailability;
  onRetry?: () => void;
  renderFrame?: (
    body: ReactNode,
    headerAction: ReactNode,
    options?: { hideHeading?: boolean },
  ) => ReactNode;
  initialFiltersOpen?: boolean;
  initialEntryId?: string;
}

function filterChoices(
  t: Translate,
  any: string,
  value: string | undefined,
  choices: readonly AuditFilterChoice[],
) {
  return [
    { value: "", label: any },
    ...choices.map(({ value, label }) => ({
      value,
      label: peopleText(t, label),
    })),
    ...(value && !choices.some((choice) => choice.value === value)
      ? [{ value, label: peopleText(t, value) }]
      : []),
  ];
}

function targetDetailContent(
  t: Translate,
  target: AuditTarget,
): ReactNode | undefined {
  if (target.kind === "person")
    return <bdi>{personName(t, target.person)}</bdi>;
  if (target.kind === "agent") {
    return <bdi>{peopleText(t, target.agent.name)}</bdi>;
  }
  const key = target.key?.trim();
  const name = (target.name ?? target.label)?.trim();
  if (key && name) {
    return (
      <>
        <bdi>{key}</bdi> <bdi>{name}</bdi>
      </>
    );
  }
  if (key) return <bdi>{key}</bdi>;
  if (name) return <bdi>{name}</bdi>;
  return undefined;
}

function actorSponsor(event: AuditEvent) {
  if (event.actor.kind === "agent") return event.actor.agent.sponsor;
  if (event.target?.kind === "agent") return event.target.agent.sponsor;
  return undefined;
}

function renderTargetDetail({
  t,
  target,
  base,
  navigation,
}: {
  t: Translate;
  target: AuditTarget;
  base: string;
  navigation: RouteNavigation;
}): ReactNode | undefined {
  const href = allowedRouteHref(base, navigation, target.href);
  const content =
    targetDetailContent(t, target) ?? (href ? <bdi>{href}</bdi> : undefined);
  if (!content) return undefined;
  if (!href) return content;
  return (
    <Link
      className={styles.target}
      variant="prose"
      href={href}
      onClick={(event) => {
        followPeopleLink(event, href, navigation.onNavigate);
      }}
    >
      {content}
    </Link>
  );
}

function EventsLoading() {
  const t = useTranslations();
  return (
    <div role="status">
      <Delayed className={styles.loadingCard}>
        <VisuallyHidden>
          {t("web.audit.auditLogView.loadingAuditEvents")}
        </VisuallyHidden>
        {[1, 2, 3, 4].map((row) => (
          <div className={styles.loadingRow} key={row}>
            <Skeleton shape="circle" className={styles.loadingMark} />
            <Skeleton className={styles.loadingWords} />
            <Skeleton className={styles.loadingTime} />
          </div>
        ))}
      </Delayed>
    </div>
  );
}

function filterSummary(
  t: Translate,
  locale: string,
  filters: AuditFilters,
  whoChoices: readonly AuditFilterChoice[],
  whatChoices: readonly AuditFilterChoice[],
  rangeChanged: boolean,
  today: string,
): string | undefined {
  const parts: string[] = [];
  if (filters.person) {
    const label = whoChoices.find(
      (choice) => choice.value === filters.person,
    )?.label;
    parts.push(label ? peopleText(t, label) : filters.person);
  }
  if (filters.actor === "people")
    parts.push(t("web.audit.auditLogView.people"));
  if (filters.actor === "agents")
    parts.push(t("web.audit.auditLogView.agents"));
  if (filters.kind) {
    const label = whatChoices.find(
      (choice) => choice.value === filters.kind,
    )?.label;
    parts.push(label ? peopleText(t, label) : filters.kind);
  }
  if (rangeChanged && filters.range) {
    parts.push(rangeLabel(t, locale, filters.range, today));
  }
  if (parts.length === 0) return undefined;
  return parts.join(", ");
}

function sentenceTargetName(
  t: Translate,
  event: AuditEvent,
  namespaceName: string,
): string | undefined {
  if (event.kind === "member.joined" || event.kind === "member.left") {
    return event.space?.name ? peopleText(t, event.space.name) : undefined;
  }
  if (event.kind === "agent.joined") {
    return namespaceName ? peopleText(t, namespaceName) : undefined;
  }
  return event.target ? auditTargetSentenceName(t, event.target) : undefined;
}

export function AuditLogView({
  namespace,
  reader,
  phone = false,
  events,
  hidden,
  filters,
  onFiltersChange,
  who,
  what,
  today,
  hasMore = false,
  loadMoreState,
  onLoadMore,
  onExport,
  initialExportOutcome,
  availability = "ready",
  onRetry,
  renderFrame,
  initialFiltersOpen = false,
  initialEntryId,
  webBase,
  ...navigation
}: AuditLogViewProps) {
  const t = useTranslations();
  const format = useFormats();
  const frameBase = useContext(FrameWebBase);
  const dateLabel = useId();
  const filterButton = useRef<HTMLButtonElement>(null);
  const moreButton = useRef<HTMLButtonElement>(null);
  const listRoot = useRef<HTMLDivElement>(null);
  const entryHeading = useRef<HTMLHeadingElement>(null);
  const focusEntryOnOpen = useRef(false);
  const [filtersOpen, setFiltersOpen] = useState(initialFiltersOpen);
  const [requestedMore, setRequestedMore] = useState(false);
  const [selectedEntryId, setSelectedEntryId] = useState<string | undefined>(
    initialEntryId,
  );
  const exportState = useAuditExport({
    filters,
    onExport,
    initialOutcome: initialExportOutcome,
  });

  const visible = newestAuditEvents(events);
  const whoOptions = who
    ? [...who].sort((a, b) => format.compare(a.label, b.label))
    : [];
  const whatOptions = what ? [...what] : [];
  const range = filters.range ?? { from: null, to: today, preset: "all-time" };
  const rangeChanged = Boolean(
    filters.range &&
    (range.from !== null || range.to !== today || range.preset !== "all-time"),
  );
  const summary = filterSummary(
    t,
    format.locale,
    filters,
    whoOptions,
    whatOptions,
    rangeChanged,
    today,
  );
  const narrowed = Boolean(summary);
  const ready = availability === "ready" || availability === "stale";
  const showExport = Boolean(onExport && ready && visible.length > 0);
  const navBase = webBase ?? frameBase;
  const fullNavigation: RouteNavigation = {
    ...navigation,
    namespace: namespace.slug,
    namespaceId: namespace.id,
  };
  const effectiveLoadMore: LoadMoreState | undefined =
    loadMoreState ?? (hasMore ? "more" : undefined);

  function focusFilterControl() {
    if (phone) moreButton.current?.focus();
    else filterButton.current?.focus();
  }

  function spaceHref(event: AuditEvent): string | undefined {
    const slug = event.space?.slug;
    if (!slug || !event.space?.id) return undefined;
    return sceneRouteHref(
      navBase,
      {
        navigation: fullNavigation,
        namespace: namespace.slug,
        spaceId: event.space.id,
        spaceSlug: slug,
      },
      "space",
    );
  }

  function renderActorClause(event: AuditEvent) {
    const actorName = auditActorSentenceName(t, event.actor);
    if (event.actor.kind === "token") {
      return t.rich("web.audit.identity.tokenActorClause", {
        name: actorName,
        token: peopleText(t, event.actor.token.name),
        actorName: (chunks: ReactNode) => (
          <strong>
            <bdi>{chunks}</bdi>
          </strong>
        ),
        tokenName: (chunks: ReactNode) => <bdi>{chunks}</bdi>,
      });
    }
    return (
      <strong>
        <bdi>{actorName}</bdi>
      </strong>
    );
  }

  function renderSentence(event: AuditEvent) {
    if (
      event.kind === "member.joined" &&
      event.actor.kind === "agent" &&
      event.target?.kind === "person"
    ) {
      const actorClause = renderActorClause(event);
      const actorText = auditActorSentenceName(t, event.actor);
      const personText = personName(t, event.target.person);
      const spaceText = event.space?.name
        ? peopleText(t, event.space.name)
        : undefined;
      return t.rich("web.audit.sentence.memberJoinedForSponsor", {
        hasSpace: spaceText ? "yes" : "no",
        actorName: actorText,
        targetName: personText,
        spaceName: spaceText ?? "",
        actor: () => actorClause,
        target: (chunks: ReactNode) => <bdi>{chunks}</bdi>,
        space: (chunks: ReactNode) => <bdi>{chunks}</bdi>,
      });
    }

    if (
      event.kind === "agent.joined" &&
      event.actor.kind !== "agent" &&
      event.target?.kind === "agent"
    ) {
      const joiningAgent = auditTargetSentenceName(t, event.target) ?? "";
      const orgName = namespace.name ? peopleText(t, namespace.name) : "";
      return t.rich(auditSentenceKey(event.kind), {
        hasTarget: orgName ? "yes" : "no",
        actorName: joiningAgent,
        targetName: orgName,
        kind: event.kind,
        actor: (chunks: ReactNode) => (
          <strong>
            <bdi>{chunks}</bdi>
          </strong>
        ),
        target: (chunks: ReactNode) => <bdi>{chunks}</bdi>,
      });
    }

    const targetName = sentenceTargetName(t, event, namespace.name);
    const actorClause = renderActorClause(event);
    const actorText = auditActorSentenceName(t, event.actor);

    return t.rich(auditSentenceKey(event.kind), {
      hasTarget: targetName ? "yes" : "no",
      actorName: actorText,
      targetName: targetName ?? "",
      kind: event.kind,
      actor: () => actorClause,
      target: (chunks: ReactNode) => <bdi>{chunks}</bdi>,
    });
  }

  function buildDetails(event: AuditEvent): AuditDetail[] {
    const rows: AuditDetail[] = [];
    if (event.target) {
      const targetNode = renderTargetDetail({
        t,
        target: event.target,
        base: navBase,
        navigation: fullNavigation,
      });
      if (targetNode) {
        rows.push({
          label: t("web.audit.auditLogView.target"),
          value: targetNode,
        });
      }
    }
    if (event.space?.name) {
      rows.push({
        label: t("web.audit.auditLogView.space"),
        value: <bdi>{peopleText(t, event.space.name)}</bdi>,
      });
    }
    const sponsor = actorSponsor(event);
    if (sponsor) {
      rows.push({
        label: t("web.audit.auditLogView.sponsor"),
        value: <bdi>{personName(t, sponsor)}</bdi>,
      });
    }
    rows.push({
      label: t("web.audit.auditLogView.when"),
      value: auditDate(t, event.occurred_at, today, format),
    });
    return rows;
  }

  function renderFilterFields(inSheet: boolean) {
    return (
      <div className={inSheet ? styles.sheetFilters : styles.popoverFilters}>
        <div className={inSheet ? styles.sheetField : styles.filterField}>
          <span className={styles.filterLabel}>
            {t("web.audit.auditLogView.who")}
          </span>
          <Choice
            label={t("web.audit.auditLogView.who")}
            phone={phone}
            search={t("web.audit.auditLogView.findAPerson")}
            value={filters.person ?? ""}
            choices={filterChoices(
              t,
              t("web.audit.auditLogView.anyone"),
              filters.person,
              whoOptions,
            )}
            onChange={(person) => {
              onFiltersChange({ ...filters, person: person || undefined });
            }}
          />
        </div>
        <div className={inSheet ? styles.sheetField : styles.filterField}>
          <span className={styles.filterLabel}>
            {t("web.audit.auditLogView.actor")}
          </span>
          <Choice
            label={t("web.audit.auditLogView.actor")}
            phone={phone}
            value={filters.actor ?? "all"}
            choices={[
              {
                value: "all",
                label: t("web.audit.auditLogView.peopleAndAgents"),
              },
              { value: "people", label: t("web.audit.auditLogView.people") },
              { value: "agents", label: t("web.audit.auditLogView.agents") },
            ]}
            onChange={(actor) => {
              onFiltersChange({
                ...filters,
                actor: actor === "all" ? undefined : actor,
              });
            }}
          />
        </div>
        <div className={inSheet ? styles.sheetField : styles.filterField}>
          <span className={styles.filterLabel}>
            {t("web.audit.auditLogView.what")}
          </span>
          <Choice
            label={t("web.audit.auditLogView.what")}
            phone={phone}
            search={t("web.audit.auditLogView.findAChange")}
            value={filters.kind ?? ""}
            choices={filterChoices(
              t,
              t("web.audit.auditLogView.anything"),
              filters.kind,
              whatOptions,
            )}
            onChange={(kind) => {
              onFiltersChange({ ...filters, kind: kind || undefined });
            }}
          />
        </div>
        <div className={inSheet ? styles.sheetField : styles.filterField}>
          <span id={dateLabel} className={styles.filterLabel}>
            {t("web.audit.auditLogView.when")}
          </span>
          <DateRangePicker
            className={inSheet ? styles.sheetRange : styles.popoverRange}
            labelId={dateLabel}
            today={today}
            value={range}
            onValueChange={(nextRange) => {
              onFiltersChange({
                ...filters,
                range: nextRange.preset === "all-time" ? undefined : nextRange,
              });
            }}
          />
        </div>
        {!inSheet && (
          <div className={styles.filterResetRow}>
            <Button
              type="button"
              variant="ghost"
              size="sm"
              disabled={!narrowed}
              onClick={() => {
                onFiltersChange({});
              }}
            >
              {t("web.audit.auditLogView.reset")}
            </Button>
          </div>
        )}
      </div>
    );
  }

  const selectedEntry =
    phone && selectedEntryId
      ? visible.find((event) => event.event_id === selectedEntryId)
      : undefined;
  const entryOpen = Boolean(selectedEntry);

  useEffect(() => {
    if (entryOpen && focusEntryOnOpen.current) {
      focusEntryOnOpen.current = false;
      entryHeading.current?.focus();
    }
  }, [entryOpen]);

  function closeEntry() {
    const previousId = selectedEntryId;
    setSelectedEntryId(undefined);
    requestAnimationFrame(() => {
      if (!previousId) return;
      const target = listRoot.current?.querySelector<HTMLButtonElement>(
        `button[data-event-id="${CSS.escape(previousId)}"]`,
      );
      (target ?? moreButton.current)?.focus();
    });
  }

  const privateCount = hidden && hidden.events > 0 && (
    <p className={styles.hiddenEvents}>
      <Icon icon={Lock} size="sm" className={styles.hiddenIcon} />
      <bdi>
        {t("web.audit.hidden.events", {
          events: hidden.events,
          spaces: hidden.private_spaces,
        })}
      </bdi>
    </p>
  );

  const filterLabel = t("web.audit.auditLogView.filter");
  const filterButtonText = summary
    ? t("web.audit.auditLogView.filterSummary", { label: filterLabel, summary })
    : filterLabel;

  const headerAction = phone ? (
    <Menu presentation="sheet">
      <MenuTrigger
        ref={moreButton}
        render={
          <IconButton
            icon={Ellipsis}
            label={t("web.audit.auditLogView.moreActions")}
          />
        }
      />
      <MenuContent
        align="end"
        aria-label={t("web.audit.auditLogView.moreActions")}
      >
        <MenuItem
          onSelect={() => {
            setFiltersOpen(true);
          }}
        >
          {filterButtonText}
        </MenuItem>
        {showExport && (
          <MenuItem
            disabled={exportState.refused || exportState.pending}
            onSelect={() => {
              void exportState.run();
            }}
          >
            {t("web.audit.auditLogExport.export")}
          </MenuItem>
        )}
      </MenuContent>
    </Menu>
  ) : (
    <div className={styles.headActions}>
      <Popover
        open={filtersOpen}
        onOpenChange={setFiltersOpen}
        presentation="popover"
      >
        <PopoverTrigger
          ref={filterButton}
          render={
            <Button
              type="button"
              variant="secondary"
              size="sm"
              className={styles.filterTrigger}
              data-active={narrowed || undefined}
              leadingIcon={ListFilter}
            />
          }
        >
          <span className={styles.filterTriggerText}>{filterButtonText}</span>
        </PopoverTrigger>
        <PopoverContent
          className={styles.filterPopover}
          align="end"
          sideOffset={6}
          aria-label={filterLabel}
        >
          {renderFilterFields(false)}
        </PopoverContent>
      </Popover>
      {showExport && <AuditLogExport filters={filters} state={exportState} />}
    </div>
  );

  if (phone && selectedEntry) {
    const targetHref = selectedEntry.target
      ? allowedRouteHref(navBase, fullNavigation, selectedEntry.target.href)
      : undefined;
    const targetContent = selectedEntry.target
      ? (targetDetailContent(t, selectedEntry.target) ??
        (targetHref ? <bdi>{targetHref}</bdi> : undefined))
      : undefined;
    const linkedSpace = spaceHref(selectedEntry);
    const sponsor = actorSponsor(selectedEntry);
    const entryBody = (
      <section
        className={styles.entryScreen}
        aria-label={t("web.audit.auditLogView.oneEntry")}
      >
        <header className={styles.entryHeader} data-phone-header="">
          <IconButton
            icon={ArrowLeft}
            label={t("web.audit.auditLogView.back")}
            onClick={closeEntry}
          />
          <h1 ref={entryHeading} tabIndex={-1} className={styles.entryTitle}>
            {t("web.audit.auditLogView.oneEntry")}
          </h1>
        </header>
        <p className={styles.entrySentence} dir="auto">
          {renderSentence(selectedEntry)}
        </p>
        <SettingsTray>
          <SettingsRows>
            {targetContent && (
              <SettingsRow
                variant="stacked"
                label={t("web.audit.auditLogView.target")}
                value={targetContent}
                href={targetHref}
                onActivate={
                  targetHref && navigation.onNavigate
                    ? () => {
                        navigation.onNavigate?.(targetHref);
                      }
                    : undefined
                }
              />
            )}
            {selectedEntry.space?.name && (
              <SettingsRow
                variant="stacked"
                label={t("web.audit.auditLogView.space")}
                value={<bdi>{peopleText(t, selectedEntry.space.name)}</bdi>}
                href={linkedSpace}
                onActivate={
                  linkedSpace && navigation.onNavigate
                    ? () => {
                        navigation.onNavigate?.(linkedSpace);
                      }
                    : undefined
                }
              />
            )}
            {sponsor && (
              <SettingsRow
                variant="stacked"
                label={t("web.audit.auditLogView.sponsor")}
                value={<bdi>{personName(t, sponsor)}</bdi>}
              />
            )}
            <SettingsRow
              variant="stacked"
              label={t("web.audit.auditLogView.when")}
              value={auditDate(t, selectedEntry.occurred_at, today, format)}
            />
          </SettingsRows>
        </SettingsTray>
      </section>
    );
    return renderFrame
      ? renderFrame(entryBody, undefined, { hideHeading: true })
      : entryBody;
  }

  const dayGroups = groupAuditEventsByDay(visible, today, format, t);

  const after =
    visible.length > 0 ? (
      <>
        {effectiveLoadMore &&
          (effectiveLoadMore !== "end" || requestedMore) &&
          onLoadMore && (
            <LoadMore
              state={effectiveLoadMore}
              onLoad={() => {
                setRequestedMore(true);
                onLoadMore();
              }}
              label={t("web.audit.auditLogView.loadMoreEvents")}
              loadingLabel={t("web.audit.auditLogView.loadingMoreEvents")}
              failedLabel={t("web.audit.auditLogView.couldntLoadMoreEvents")}
            />
          )}
        {privateCount}
      </>
    ) : privateCount ? (
      <div className={styles.log} role="status">
        {privateCount}
      </div>
    ) : narrowed ? (
      <div role="status">
        <EmptyState
          reason="filtered"
          placement="inline"
          headingLevel={2}
          title={t("web.audit.auditLogView.noMatch")}
          action={
            <Button
              variant="secondary"
              size="sm"
              onClick={() => {
                focusFilterControl();
                onFiltersChange({});
              }}
            >
              {t("web.audit.auditLogView.clearFilter")}
            </Button>
          }
          description={null}
        />
      </div>
    ) : (
      <div role="status">
        <PageListState
          title={t("web.audit.auditLogView.noEventsYet")}
          line=""
        />
      </div>
    );

  const body = (
    <section
      ref={listRoot}
      className={styles.log}
      aria-label={t("web.audit.auditLogView.auditLog")}
      data-phone={phone || undefined}
    >
      {availability === "stale" ? (
        <OfflineNotice onRetry={onRetry} />
      ) : (
        <FrameOfflineNotice />
      )}
      {phone && exportState.outcome && (
        <OutcomeLine
          id={exportState.outcomeId}
          className={styles.phoneExportOutcome}
          outcome={exportState.outcome}
          onRetry={() => {
            moreButton.current?.focus();
            void exportState.run();
          }}
        />
      )}
      {phone && (
        <PhoneSheet open={filtersOpen} onOpenChange={setFiltersOpen}>
          <PhoneSheetContent
            variant="question"
            initialFocus="content"
            title={filterLabel}
            titleAction={
              <DrawerClose
                className={styles.sheetDone}
                render={<Button variant="ghost" size="sm" />}
              >
                {t("web.audit.auditLogView.done")}
              </DrawerClose>
            }
            finalFocus={() => moreButton.current}
            detail={
              <div className={styles.sheetBody} data-drawer-no-drag="">
                {renderFilterFields(true)}
              </div>
            }
          >
            {narrowed && (
              <div className={styles.sheetResetRow}>
                <Button
                  type="button"
                  variant="ghost"
                  size="touch"
                  className={styles.sheetResetButton}
                  onClick={() => {
                    onFiltersChange({});
                  }}
                >
                  {t("web.audit.auditLogView.reset")}
                </Button>
              </div>
            )}
          </PhoneSheetContent>
        </PhoneSheet>
      )}
      {availability === "loading" && <EventsLoading />}
      {availability === "failed" && (
        <PageListState
          pose="error"
          title={t("web.audit.auditLogView.theAuditLogCouldntLoad")}
          line={t("web.audit.auditLogView.tryAgainToSeeWho")}
          action={{
            label: t("web.audit.auditLogView.tryAgain"),
            onClick: () => {
              focusFilterControl();
              if (onRetry) onRetry();
              else window.location.reload();
            },
          }}
        />
      )}
      {ready && visible.length > 0 && (
        <ol
          className={styles.days}
          aria-label={t("web.audit.auditLogView.auditEvents")}
        >
          {dayGroups.map((group) => (
            <li className={styles.day} key={group.dayKey}>
              <h2 className={styles.dayHeading}>{group.heading}</h2>
              <AuditRowGroup phone={phone} listLabel={group.heading}>
                {group.events.map((event) => (
                  <AuditRow
                    key={event.event_id}
                    listItem
                    phone={phone}
                    data-event-id={event.event_id}
                    actor={auditActor(t, event.actor, reader)}
                    sentence={renderSentence(event)}
                    time={auditTime(event.occurred_at, format)}
                    dateTime={event.occurred_at}
                    details={buildDetails(event)}
                    onOpen={
                      phone
                        ? () => {
                            focusEntryOnOpen.current = true;
                            setSelectedEntryId(event.event_id);
                          }
                        : undefined
                    }
                  />
                ))}
              </AuditRowGroup>
            </li>
          ))}
        </ol>
      )}
      {ready && after}
    </section>
  );

  return renderFrame ? renderFrame(body, headerAction) : body;
}
