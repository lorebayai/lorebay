"use client";

import { useLocale, useTranslations } from "#translator";
import { AgeLine } from "@lorebay/ui/age-line";
import { BulkAction, BulkActionBar } from "@lorebay/ui/bulk-action-bar";
import { Button } from "@lorebay/ui/button";
import { Checkbox, CheckboxIndicator } from "@lorebay/ui/checkbox";
import { EmptyState } from "@lorebay/ui/empty-state";
import { FoldRow } from "@lorebay/ui/fold-row";
import { useFormats } from "@lorebay/ui/format";
import { Icon } from "@lorebay/ui/icon";
import { IconButton } from "@lorebay/ui/icon-button";
import { LoadMore, type LoadMoreState } from "@lorebay/ui/load-more";
import { Menu, MenuContent, MenuItem, MenuTrigger } from "@lorebay/ui/menu";
import { Notice } from "@lorebay/ui/notice";
import { OutcomeLine, type WriteOutcome } from "@lorebay/ui/outcome-line";
import {
  PhoneSheet,
  PhoneSheetAction,
  PhoneSheetContent,
} from "@lorebay/ui/phone-sheet";
import { StackedBar } from "@lorebay/ui/stacked-bar";
import {
  ChoiceChip,
  MoreFiltersChip,
  ToggleChips,
} from "@lorebay/ui/toggle-chips";
import {
  ArrowLeft,
  ChevronDown,
  ChevronUp,
  Ellipsis,
  FileText,
  SlidersHorizontal,
  X,
} from "lucide-react";
import { useContext, useEffect, useRef, useState, type ReactNode } from "react";
import type {
  KnowledgeFlagCode,
  KnowledgeHealth,
  KnowledgeHealthItem,
} from "../../../../api/knowledge";
import { FrameWebBase } from "../../../../shell/app-frame";
import { FrameOfflineNotice } from "../../../../shell/frame-offline-notice";
import { AddressStateView } from "../../../../shell/not-found/address-state-view";
import {
  viewStateKey,
  type SceneNavigation,
} from "../../../../shell/route-navigation";
import { NoListMatches } from "../../../../shell/state-view";
import { MAX_LIST_PAGE } from "../../../../web-settings";
import {
  coreHealthFlags,
  folderBarParts,
  hasHealthDrift,
  healthFlagLabel,
  healthFlagReason,
  healthFlagTone,
  isBulkMarkableFlag,
  knowledgeAddress,
  mergeHealthItems,
  totalHealthOccurrences,
  visibleDriftFlags,
  type HealthMarkOutcome,
  type HealthMarkTarget,
  type HealthWaits,
} from "./health-model";
import css from "./health-view.module.css";

export interface HealthViewProps extends SceneNavigation {
  reader: string;
  namespaceId: string;
  health: KnowledgeHealth;
  waits: HealthWaits;
  activeFlag?: KnowledgeFlagCode;
  activeFolder?: string;
  phone: boolean;
  canWrite: boolean;
  spaceBanner?: ReactNode;
  onEntry: (item: KnowledgeHealthItem) => void;
  onBack: () => void;
  onFlagChange: (flag?: KnowledgeFlagCode) => void;
  onFolderChange: (folder?: string) => void;
  onFiltersChange?: (next: {
    flag?: KnowledgeFlagCode;
    folder?: string;
  }) => void;
  onLoadMore?: (cursor: string) => Promise<{
    health: KnowledgeHealth;
    waits: HealthWaits;
  }>;
  onMark: (
    targets: readonly HealthMarkTarget[],
    submissionKey: string,
  ) => Promise<HealthMarkOutcome>;
}

function batchSubmissionKey(
  reader: string,
  namespaceId: string,
  spaceId: string,
  targets: readonly HealthMarkTarget[],
) {
  return JSON.stringify([
    reader,
    namespaceId,
    spaceId,
    targets.map(({ id, version }) => [id, version]),
  ]);
}

function mergeRefreshedPage(
  current: KnowledgeHealth["items"],
  page1: KnowledgeHealth["items"],
): KnowledgeHealth["items"] {
  const byId = new Map(page1.map((item) => [item.id, item]));
  const updatedIds = new Set(page1.map((item) => item.id));
  const tail = current.filter((item) => !updatedIds.has(item.id));
  return [...page1.map((item) => byId.get(item.id) ?? item), ...tail];
}

export function HealthView(props: HealthViewProps) {
  const frameBase = useContext(FrameWebBase);
  const scope = { ...props, webBase: props.webBase ?? frameBase };
  if (!knowledgeAddress(scope, "health")) {
    return (
      <AddressStateView
        state="unknown"
        phone={props.phone}
        onBack={props.onBack}
      />
    );
  }
  const viewKey = viewStateKey(
    props.reader,
    props.namespaceId,
    props.spaceId,
    props.activeFlag ?? "",
    props.activeFolder ?? "",
  );
  return <HealthContents {...scope} viewKey={viewKey} />;
}

function HealthContents({
  viewKey,
  reader,
  namespaceId,
  spaceId,
  navigation,
  health,
  waits: initialWaits,
  activeFlag,
  activeFolder,
  phone,
  canWrite,
  spaceBanner,
  onEntry,
  onBack,
  onFlagChange,
  onFolderChange,
  onFiltersChange,
  onLoadMore,
  onMark,
}: HealthViewProps & { viewKey: string }) {
  const locale = useLocale();
  const t = useTranslations();
  const format = useFormats();
  const [items, setItems] = useState<KnowledgeHealth["items"]>(health.items);
  const [nextCursor, setNextCursor] = useState<string | null>(
    health.next_cursor,
  );
  const [loadedExtra, setLoadedExtra] = useState(false);
  const [waits, setWaits] = useState<HealthWaits>(initialWaits);
  const [loadState, setLoadState] = useState<LoadMoreState>(
    health.next_cursor ? "more" : "end",
  );
  const [selected, setSelected] = useState<readonly HealthMarkTarget[]>([]);
  const [selecting, setSelecting] = useState(false);
  const [submitting, setSubmitting] = useState(false);
  const [outcome, setOutcome] = useState<WriteOutcome>();
  const [completion, setCompletion] = useState<string>();
  const [expanded, setExpanded] = useState<ReadonlySet<string>>(new Set());
  const [filtersOpen, setFiltersOpen] = useState(false);
  const mayWrite =
    canWrite && navigation.permissions?.has("write_content") === true;
  const driftVisible = hasHealthDrift(health.counts);
  const [prevState, setPrevState] = useState({
    viewKey,
    health,
    mayWrite,
    driftVisible,
  });
  const readGenRef = useRef(0);
  const filterButtonRef = useRef<HTMLButtonElement>(null);
  const lastAttemptRef = useRef<string | undefined>(undefined);
  const submittingRef = useRef(false);

  if (
    prevState.viewKey !== viewKey ||
    prevState.health !== health ||
    prevState.mayWrite !== mayWrite ||
    prevState.driftVisible !== driftVisible
  ) {
    const scopeChanged =
      prevState.viewKey !== viewKey ||
      prevState.mayWrite !== mayWrite ||
      prevState.driftVisible !== driftVisible;
    setPrevState({ viewKey, health, mayWrite, driftVisible });
    setWaits(initialWaits);
    if (scopeChanged) {
      setItems(health.items);
      setNextCursor(health.next_cursor);
      setLoadedExtra(false);
      setLoadState(health.next_cursor ? "more" : "end");
      setSelected([]);
      setSelecting(false);
      setExpanded(new Set());
      setFiltersOpen(false);
    } else {
      const nextItems = loadedExtra
        ? mergeRefreshedPage(items, health.items)
        : health.items;
      setItems(nextItems);
      if (!loadedExtra) {
        setNextCursor(health.next_cursor);
        setLoadState(health.next_cursor ? "more" : "end");
      }
      const page1ById = new Map(health.items.map((item) => [item.id, item]));
      setSelected(
        selected.filter((picked) => {
          const fresh = page1ById.get(picked.id);
          if (!fresh) return loadedExtra;
          return fresh.version === picked.version && fresh.can_mark;
        }),
      );
    }
  }

  useEffect(() => {
    readGenRef.current += 1;
  }, [viewKey, health, driftVisible]);

  const counts = health.counts;
  const driftItems = visibleDriftFlags(counts);
  const isDriftActive =
    activeFlag !== undefined &&
    !coreHealthFlags.some(({ id }) => id === activeFlag);
  const effectiveFlag = isDriftActive && !driftVisible ? undefined : activeFlag;
  const canBulkHere = mayWrite && isBulkMarkableFlag(effectiveFlag);
  const eligibleItems = canBulkHere
    ? items.filter((item) => item.can_mark)
    : [];
  const hasEligible = eligibleItems.length > 0;
  const showSelection = canBulkHere && (!phone || selecting);
  const selectedIds = new Set(selected.map(({ id }) => id));
  const atCap = selected.length >= MAX_LIST_PAGE;
  const allEligibleSelected =
    eligibleItems.length > 0 &&
    eligibleItems.every((item) => selectedIds.has(item.id));
  const canAddMore =
    !atCap && eligibleItems.some((item) => !selectedIds.has(item.id));
  const activeFolderObj =
    activeFolder !== undefined
      ? health.folders.find(
          (folder) => folder.path.toLowerCase() === activeFolder.toLowerCase(),
        )
      : undefined;
  const activeFolderName = activeFolderObj?.name ?? activeFolder;
  const maxFolderTotal = health.folders.reduce(
    (max, folder) => Math.max(max, totalHealthOccurrences(folder.counts)),
    1,
  );
  const hasFilter = Boolean(effectiveFlag || activeFolder !== undefined);
  const genuinelyEmpty =
    health.flagged === 0 &&
    waits.total === 0 &&
    health.folders.length === 0 &&
    items.length === 0 &&
    !hasFilter;

  const filterChoices: {
    id?: KnowledgeFlagCode;
    label: string;
    count: number;
  }[] = [
    {
      id: undefined,
      label: t("web.library.health.filterAll"),
      count: health.flagged,
    },
    ...coreHealthFlags.map(({ id }) => ({
      id,
      label: healthFlagLabel(t, id),
      count: counts[id],
    })),
    ...driftItems.map(({ id, count }) => ({
      id,
      label: healthFlagLabel(t, id),
      count,
    })),
  ];

  function updateFilters(next: { flag?: KnowledgeFlagCode; folder?: string }) {
    setSelected([]);
    setSelecting(false);
    setFiltersOpen(false);
    setOutcome(undefined);
    setCompletion(undefined);
    if (onFiltersChange) {
      onFiltersChange(next);
      return;
    }
    if (next.flag !== activeFlag) onFlagChange(next.flag);
    if (next.folder !== activeFolder) onFolderChange(next.folder);
  }

  function toggleRow(item: KnowledgeHealthItem, checked: boolean) {
    if (!canBulkHere || !item.can_mark) return;
    setOutcome(undefined);
    setCompletion(undefined);
    setSelected((current) => {
      if (checked) {
        if (current.some((picked) => picked.id === item.id)) return current;
        if (current.length >= MAX_LIST_PAGE) return current;
        return [...current, { id: item.id, version: item.version }];
      }
      return current.filter((picked) => picked.id !== item.id);
    });
  }

  function toggleAll() {
    setOutcome(undefined);
    setCompletion(undefined);
    if (allEligibleSelected || !canAddMore) {
      setSelected([]);
      return;
    }
    const existing = new Set(selected.map(({ id }) => id));
    const room = MAX_LIST_PAGE - selected.length;
    const additions = eligibleItems
      .filter((item) => !existing.has(item.id))
      .slice(0, room)
      .map((item) => ({ id: item.id, version: item.version }));
    setSelected([...selected, ...additions]);
  }

  function cancelSelection() {
    setSelecting(false);
    setSelected([]);
  }

  function toggleExpanded(id: string) {
    setExpanded((current) => {
      const next = new Set(current);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  }

  async function handleLoadMore() {
    if (!onLoadMore || !nextCursor || loadState === "loading") return;
    const token = ++readGenRef.current;
    setLoadState("loading");
    try {
      const next = await onLoadMore(nextCursor);
      if (readGenRef.current !== token) return;
      if (
        next.health.namespace_id !== namespaceId ||
        next.health.space_id !== spaceId
      ) {
        return;
      }
      setItems((current) => mergeHealthItems(current, next.health.items));
      setNextCursor(next.health.next_cursor);
      setLoadedExtra(true);
      setWaits(next.waits);
      setLoadState(next.health.next_cursor ? "more" : "end");
    } catch {
      if (readGenRef.current !== token) return;
      setLoadState("failed");
    }
  }

  async function submitBulkMark() {
    if (!canBulkHere || !selected.length || submittingRef.current) return;
    const targets = selected.filter((picked) =>
      items.some(
        (item) =>
          item.id === picked.id &&
          item.version === picked.version &&
          item.can_mark,
      ),
    );
    if (!targets.length) {
      setSelected([]);
      return;
    }
    submittingRef.current = true;
    setSubmitting(true);
    setOutcome(undefined);
    setCompletion(undefined);
    const submissionKey = batchSubmissionKey(
      reader,
      namespaceId,
      spaceId,
      targets,
    );
    lastAttemptRef.current = submissionKey;
    try {
      const result = await onMark(targets, submissionKey);
      if (lastAttemptRef.current !== submissionKey) return;
      const dropIds = new Set([...result.clearedIds, ...result.staleIds]);
      if (dropIds.size > 0) {
        setSelected((current) =>
          current.filter((picked) => !dropIds.has(picked.id)),
        );
      }
      if (result.kind === "done") {
        setCompletion(result.message);
        setSelecting(false);
      } else if (result.kind === "unknown") {
        setOutcome({ kind: "unknown", message: result.message });
      } else if (result.kind === "failed") {
        setOutcome({ kind: "failed", message: result.message });
      } else {
        setOutcome({ kind: "refused", message: result.message });
      }
    } catch {
      if (lastAttemptRef.current !== submissionKey) return;
      setOutcome({
        kind: "unknown",
        message: t("web.library.health.markFailed"),
      });
    } finally {
      submittingRef.current = false;
      setSubmitting(false);
    }
  }

  const activeFlagChoice =
    filterChoices.find(({ id }) => id === effectiveFlag) ?? filterChoices[0];

  const listMarkup = items.length ? (
    <>
      <ul className={css.list}>
        {items.map((item) => {
          const [primaryFlag, ...extraFlags] = item.flags;
          const isExpanded = expanded.has(item.id);
          const rowEligible = canBulkHere && item.can_mark;
          const isChecked = selectedIds.has(item.id);
          const extraId = `health-flags-${item.id}`;
          const primaryText = primaryFlag
            ? healthFlagReason(t, primaryFlag, locale, item.review_date)
            : undefined;
          const reasonText =
            primaryText && extraFlags.length > 0
              ? t("web.library.health.moreFlagsInline", {
                  reason: primaryText,
                  count: extraFlags.length,
                })
              : primaryText;
          return (
            <li key={item.id} className={css.item}>
              <div className={css.itemMain}>
                {showSelection && (
                  <div className={css.selectSlot}>
                    {rowEligible ? (
                      <Checkbox
                        aria-label={t("web.library.health.selectEntry", {
                          name: `\u2068${item.name}\u2069`,
                        })}
                        checked={isChecked}
                        disabled={submitting || (!isChecked && atCap)}
                        onCheckedChange={(checked) => {
                          toggleRow(item, checked === true);
                        }}
                      >
                        <CheckboxIndicator />
                      </Checkbox>
                    ) : null}
                  </div>
                )}
                <button
                  type="button"
                  className={css.row}
                  data-health-row=""
                  onClick={() => {
                    onEntry(item);
                  }}
                >
                  <Icon icon={FileText} />
                  <span className={css.rowBody}>
                    <strong className={css.rowTitle}>{item.name}</strong>
                    {reasonText && primaryFlag && (
                      <span
                        className={css.reason}
                        data-flag={healthFlagTone(primaryFlag.flag)}
                      >
                        <i aria-hidden="true" />
                        <span>{reasonText}</span>
                      </span>
                    )}
                  </span>
                  {!phone && (
                    <span className={css.reads}>
                      {t("web.library.health.agentReads", {
                        count: item.agent_reads.reads,
                      })}
                    </span>
                  )}
                </button>
              </div>
              {extraFlags.length > 0 && (
                <div className={css.disclosureRow}>
                  <button
                    type="button"
                    className={css.moreFlags}
                    aria-expanded={isExpanded}
                    aria-controls={extraId}
                    onClick={() => {
                      toggleExpanded(item.id);
                    }}
                  >
                    {isExpanded
                      ? t("web.library.health.hideMoreFlags")
                      : t("web.library.health.showMoreFlags", {
                          count: extraFlags.length,
                        })}
                    {isExpanded ? (
                      <ChevronUp aria-hidden="true" />
                    ) : (
                      <ChevronDown aria-hidden="true" />
                    )}
                  </button>
                  <ul
                    id={extraId}
                    className={css.extraFlags}
                    hidden={!isExpanded}
                  >
                    {extraFlags.map((flag) => (
                      <li
                        key={`${flag.flag}:${flag.label}`}
                        className={css.reason}
                        data-flag={healthFlagTone(flag.flag)}
                      >
                        <i aria-hidden="true" />
                        <span>
                          {healthFlagReason(t, flag, locale, item.review_date)}
                        </span>
                      </li>
                    ))}
                  </ul>
                </div>
              )}
            </li>
          );
        })}
      </ul>
      {nextCursor && onLoadMore && (
        <LoadMore
          state={loadState}
          onLoad={() => {
            void handleLoadMore();
          }}
          label={t("web.library.health.loadMore")}
          loadingLabel={t("web.library.health.loadingMore")}
          failedLabel={t("web.library.health.loadMoreFailed")}
          endLabel=""
        />
      )}
    </>
  ) : (
    <NoListMatches
      message={
        hasFilter
          ? t("web.library.health.noMatches")
          : t("web.library.health.noneFlagged")
      }
      actionLabel={hasFilter ? t("web.library.health.showAll") : undefined}
      onClear={
        hasFilter
          ? () => {
              updateFilters({ flag: undefined, folder: undefined });
            }
          : undefined
      }
    />
  );

  const bulkActions = (
    <>
      {!phone && (
        <BulkAction
          variant="ghost"
          size="md"
          disabled={submitting}
          onClick={cancelSelection}
        >
          {t("web.library.health.cancelSelection")}
        </BulkAction>
      )}
      <BulkAction
        variant="primary"
        size={phone ? "touch" : "md"}
        disabled={!selected.length || submitting}
        loading={submitting}
        onClick={() => {
          void submitBulkMark();
        }}
      >
        {t("web.library.health.markUpToDate")}
      </BulkAction>
    </>
  );

  const removableChip = (
    label: string,
    value: string,
    onRemove: () => void,
  ) => (
    <Button
      variant="secondary"
      size={phone ? "touch" : "sm"}
      trailingIcon={X}
      className={css.activeChip}
      aria-label={t("web.library.health.removeFilterAria", {
        label: `${label} (${value})`,
      })}
      onClick={onRemove}
    >
      {t("web.library.health.flagWithCount", { label, count: value })}
    </Button>
  );

  return (
    <article
      className={css.page}
      data-health-view=""
      data-phone={phone || undefined}
      data-empty={genuinelyEmpty || undefined}
    >
      {phone && selecting && canBulkHere ? (
        <div className={css.phoneSelectionHeader}>
          <Button variant="ghost" size="touch" onClick={cancelSelection}>
            {t("web.library.health.cancelSelection")}
          </Button>
          <strong role="status">
            {selected.length
              ? format.number(selected.length)
              : t("web.library.health.selectEntries")}
          </strong>
          <Button variant="ghost" size="touch" onClick={toggleAll}>
            {allEligibleSelected || !canAddMore
              ? t("web.library.health.selectNone")
              : t("web.library.health.selectAll")}
          </Button>
        </div>
      ) : (
        <>
          {phone && !genuinelyEmpty && (
            <div className={css.phoneBar}>
              <Button
                className={css.back}
                variant="ghost"
                size="touch"
                leadingIcon={ArrowLeft}
                onClick={onBack}
              >
                {t("web.library.health.backToKnowledge")}
              </Button>
              {canBulkHere && hasEligible && (
                <Menu presentation="sheet">
                  <MenuTrigger
                    render={
                      <IconButton
                        icon={Ellipsis}
                        label={t("web.library.health.moreActions")}
                      />
                    }
                  />
                  <MenuContent>
                    <MenuItem
                      onSelect={() => {
                        setSelecting(true);
                      }}
                    >
                      {t("web.library.health.selectEntries")}
                    </MenuItem>
                  </MenuContent>
                </Menu>
              )}
            </div>
          )}
          <header className={css.header}>
            <h1>{t("web.library.health.title")}</h1>
            {!phone && !genuinelyEmpty && (
              <Button
                variant="ghost"
                size="sm"
                leadingIcon={ArrowLeft}
                onClick={onBack}
              >
                {t("web.library.health.backToKnowledge")}
              </Button>
            )}
          </header>
        </>
      )}
      {spaceBanner}
      <FrameOfflineNotice />
      {completion && (
        <Notice tone="success" role="status">
          {completion}
        </Notice>
      )}
      <OutcomeLine outcome={outcome} />
      {genuinelyEmpty ? (
        <div className={css.emptyWrap}>
          <EmptyState
            reason="seal"
            title={t("web.library.health.emptyTitle")}
            description={t("web.library.health.emptyLine")}
            action={
              <Button
                variant="primary"
                size={phone ? "touch" : "lg"}
                onClick={onBack}
              >
                {t("web.library.health.backToKnowledge")}
              </Button>
            }
          />
        </div>
      ) : (
        <>
          {!(phone && selecting && canBulkHere) && (
            <div className={css.filterRow}>
              {phone ? (
                <div className={css.phoneFilters}>
                  <Button
                    ref={filterButtonRef}
                    variant="secondary"
                    size="touch"
                    leadingIcon={SlidersHorizontal}
                    className={css.phoneFilterButton}
                    onClick={() => {
                      setFiltersOpen(true);
                    }}
                  >
                    {t("web.library.health.flagWithCount", {
                      label: activeFlagChoice?.label ?? "",
                      count: format.number(activeFlagChoice?.count ?? 0),
                    })}
                  </Button>
                  {activeFolder !== undefined &&
                    removableChip(
                      t("web.library.health.filterFolder"),
                      activeFolderName ?? activeFolder,
                      () => {
                        updateFilters({
                          flag: activeFlag,
                          folder: undefined,
                        });
                      },
                    )}
                </div>
              ) : (
                <ToggleChips variant="wrap" className={css.chips}>
                  {filterChoices
                    .filter(
                      ({ id }) =>
                        id === undefined ||
                        coreHealthFlags.some((core) => core.id === id),
                    )
                    .map(({ id, label, count }) => (
                      <ChoiceChip
                        key={id ?? "all"}
                        pressed={effectiveFlag === id}
                        count={count}
                        onPressedChange={() => {
                          updateFilters({
                            flag: effectiveFlag === id ? undefined : id,
                            folder: activeFolder,
                          });
                        }}
                      >
                        {label}
                      </ChoiceChip>
                    ))}
                  {driftItems.length > 0 && (
                    <Menu>
                      <MenuTrigger
                        render={
                          <MoreFiltersChip
                            label={t("web.library.health.moreFilters")}
                            count={
                              isDriftActive ? undefined : driftItems.length
                            }
                          />
                        }
                      />
                      <MenuContent>
                        {driftItems.map(({ id, count }) => (
                          <MenuItem
                            key={id}
                            value={id}
                            onSelect={() => {
                              updateFilters({ flag: id, folder: activeFolder });
                            }}
                          >
                            {t("web.library.health.flagWithCount", {
                              label: healthFlagLabel(t, id),
                              count: format.number(count),
                            })}
                          </MenuItem>
                        ))}
                      </MenuContent>
                    </Menu>
                  )}
                  {isDriftActive &&
                    effectiveFlag &&
                    removableChip(
                      healthFlagLabel(t, effectiveFlag),
                      format.number(counts[effectiveFlag] ?? 0),
                      () => {
                        updateFilters({
                          flag: undefined,
                          folder: activeFolder,
                        });
                      },
                    )}
                  {activeFolder !== undefined &&
                    removableChip(
                      t("web.library.health.filterFolder"),
                      activeFolderName ?? activeFolder,
                      () => {
                        updateFilters({ flag: activeFlag, folder: undefined });
                      },
                    )}
                </ToggleChips>
              )}
            </div>
          )}
          {phone && (
            <PhoneSheet open={filtersOpen} onOpenChange={setFiltersOpen}>
              <PhoneSheetContent
                title={t("web.library.health.filterSheetTitle")}
                finalFocus={() => filterButtonRef.current}
              >
                <div className={css.sheetList}>
                  {filterChoices.map(({ id, label, count }) => (
                    <Button
                      key={id ?? "all"}
                      variant={effectiveFlag === id ? "secondary" : "ghost"}
                      size="touch"
                      className={css.sheetChoice}
                      onClick={() => {
                        updateFilters({ flag: id, folder: activeFolder });
                      }}
                    >
                      {t("web.library.health.flagWithCount", {
                        label,
                        count: format.number(count),
                      })}
                    </Button>
                  ))}
                </div>
                <PhoneSheetAction variant="primary">
                  {t("web.library.health.done")}
                </PhoneSheetAction>
              </PhoneSheetContent>
            </PhoneSheet>
          )}
          {showSelection && atCap && (
            <p className={css.capNote} role="status">
              {t("web.library.health.selectionLimit", { max: MAX_LIST_PAGE })}
            </p>
          )}
          <section
            className={css.entries}
            aria-label={t("web.library.health.flaggedEntries")}
          >
            {listMarkup}
          </section>
          {canBulkHere && (!phone || selected.length > 0) && (
            <BulkActionBar
              variant="docked"
              selectedCount={selected.length}
              actions={bulkActions}
            />
          )}
          {(health.folders.length > 0 || waits.total > 0) && (
            <div className={css.folds}>
              {health.folders.length > 0 && (
                <FoldRow
                  variant="header"
                  label={t("web.library.health.byFolder")}
                  count={format.number(health.folders.length)}
                >
                  <p className={css.foldHint}>
                    {t("web.library.health.folderShareNote")}
                  </p>
                  <div className={css.folders}>
                    {health.folders.map((folder) => {
                      const parts = folderBarParts(t, folder.counts);
                      const folderTotal = totalHealthOccurrences(folder.counts);
                      const isPicked =
                        activeFolder !== undefined &&
                        activeFolder.toLowerCase() ===
                          folder.path.toLowerCase();
                      return (
                        <div
                          key={folder.path}
                          className={css.folder}
                          data-selected={isPicked || undefined}
                        >
                          <div className={css.folderHead}>
                            <button
                              type="button"
                              className={css.folderButton}
                              aria-pressed={isPicked}
                              onClick={() => {
                                updateFilters({
                                  flag: activeFlag,
                                  folder: isPicked ? undefined : folder.path,
                                });
                              }}
                            >
                              {folder.name}
                            </button>
                            <span className={css.folderCount}>
                              {t("web.library.health.folderFlagCount", {
                                count: folderTotal,
                              })}
                            </span>
                          </div>
                          <div className={css.folderTrack}>
                            <div
                              className={css.folderFill}
                              style={{
                                inlineSize: `${String(Math.max(8, (folderTotal / maxFolderTotal) * 100))}%`,
                              }}
                            >
                              <StackedBar
                                name={t("web.library.health.folderBarName", {
                                  name: folder.name,
                                })}
                                variant="state"
                                parts={parts}
                                legend
                                cells={false}
                              />
                            </div>
                          </div>
                        </div>
                      );
                    })}
                  </div>
                </FoldRow>
              )}
              {waits.total > 0 && (
                <FoldRow
                  variant="header"
                  label={t("web.library.health.changesWaitingTitle")}
                  count={t("web.library.health.oldestAge", {
                    age: format.age(waits.oldestMinutes),
                  })}
                >
                  <AgeLine waits={waits} phone={phone} />
                </FoldRow>
              )}
            </div>
          )}
        </>
      )}
    </article>
  );
}
