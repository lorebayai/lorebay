"use client";

import { useTranslations } from "#translator";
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
  FilterChip,
  MoreFiltersChip,
  ToggleChips,
} from "@lorebay/ui/toggle-chips";
import { ArrowLeft, Ellipsis, FileText, SlidersHorizontal } from "lucide-react";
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
    props.activeFlag ?? "all",
    props.activeFolder ?? "all",
  );
  return <HealthContents key={viewKey} {...scope} />;
}

function HealthContents({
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
  onLoadMore,
  onMark,
}: HealthViewProps) {
  const t = useTranslations();
  const format = useFormats();
  const [items, setItems] = useState<KnowledgeHealth["items"]>(health.items);
  const [nextCursor, setNextCursor] = useState<string | null>(
    health.next_cursor,
  );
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
  const [prevHealth, setPrevHealth] = useState(health);
  const [prevMayWrite, setPrevMayWrite] = useState(mayWrite);
  const readGenRef = useRef(0);
  const filterButtonRef = useRef<HTMLButtonElement>(null);
  const lastAttemptRef = useRef<string | undefined>(undefined);
  const submittingRef = useRef(false);

  // Replace appended pages and prune stale selections whenever the server refreshes the first page.
  if (prevHealth !== health || prevMayWrite !== mayWrite) {
    setPrevHealth(health);
    setPrevMayWrite(mayWrite);
    setItems(health.items);
    setNextCursor(health.next_cursor);
    setWaits(initialWaits);
    setLoadState(health.next_cursor ? "more" : "end");
    setSelected(
      !mayWrite
        ? []
        : selected.filter((picked) =>
            health.items.some(
              (item) =>
                item.id === picked.id &&
                item.version === picked.version &&
                item.can_mark,
            ),
          ),
    );
    if (!mayWrite) setSelecting(false);
  }

  useEffect(() => {
    readGenRef.current += 1;
  }, [health]);

  const counts = health.counts;
  const driftItems = visibleDriftFlags(counts);
  const isDriftActive =
    activeFlag !== undefined &&
    !coreHealthFlags.some(({ id }) => id === activeFlag);
  const effectiveFlag =
    isDriftActive && !hasHealthDrift(counts) ? undefined : activeFlag;
  const canBulkHere = mayWrite && isBulkMarkableFlag(effectiveFlag);
  const eligibleItems = canBulkHere
    ? items.filter((item) => item.can_mark)
    : [];
  const hasEligible = eligibleItems.length > 0;
  const showSelection = canBulkHere && (!phone || selecting);
  const selectedIds = new Set(selected.map(({ id }) => id));
  const cappedEligible = eligibleItems.slice(0, MAX_LIST_PAGE);
  const allSelected =
    cappedEligible.length > 0 &&
    cappedEligible.every((item) => selectedIds.has(item.id));
  const activeFolderObj = activeFolder
    ? health.folders.find(
        (folder) => folder.path.toLowerCase() === activeFolder.toLowerCase(),
      )
    : undefined;
  const activeFolderName = activeFolderObj?.name ?? activeFolder;
  const maxFolderTotal = health.folders.reduce(
    (max, folder) => Math.max(max, totalHealthOccurrences(folder.counts)),
    1,
  );
  const hasFilter = Boolean(effectiveFlag || activeFolder);
  const genuinelyEmpty =
    health.flagged === 0 &&
    waits.total === 0 &&
    health.folders.length === 0 &&
    items.length === 0 &&
    !hasFilter;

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
    if (allSelected) {
      setSelected([]);
      return;
    }
    setSelected(
      cappedEligible.map((item) => ({ id: item.id, version: item.version })),
    );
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
      } else if (result.kind === "partly_done") {
        setOutcome({ kind: "refused", message: result.message });
      } else if (result.kind === "refused") {
        setOutcome({ kind: "refused", message: result.message });
      } else if (result.kind === "unknown") {
        setOutcome({ kind: "unknown", message: result.message });
      } else {
        setOutcome({ kind: "failed", message: result.message });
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

  function applyFlag(flag?: KnowledgeFlagCode) {
    setSelected([]);
    setSelecting(false);
    setFiltersOpen(false);
    setOutcome(undefined);
    setCompletion(undefined);
    onFlagChange(flag);
  }

  function applyFolder(folder?: string) {
    setSelected([]);
    setSelecting(false);
    setFiltersOpen(false);
    setOutcome(undefined);
    setCompletion(undefined);
    onFolderChange(folder);
  }

  const activeFlagLabel = effectiveFlag
    ? healthFlagLabel(t, effectiveFlag)
    : t("web.library.health.filterAll");
  const activeFlagCount = effectiveFlag
    ? (counts[effectiveFlag] ?? 0)
    : health.flagged;

  const listMarkup = items.length ? (
    <>
      <ul className={css.list}>
        {items.map((item) => {
          const [primaryFlag, ...extraFlags] = item.flags;
          const isExpanded = expanded.has(item.id);
          const rowEligible = canBulkHere && item.can_mark;
          const extraId = `health-flags-${item.id}`;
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
                        checked={selectedIds.has(item.id)}
                        disabled={submitting}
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
                    {primaryFlag && (
                      <span
                        className={css.reason}
                        data-flag={healthFlagTone(primaryFlag.flag)}
                      >
                        <i aria-hidden="true" />
                        <span>{healthFlagReason(t, primaryFlag)}</span>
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
                {extraFlags.length > 0 && (
                  <button
                    type="button"
                    className={css.moreFlags}
                    aria-expanded={isExpanded}
                    aria-controls={extraId}
                    aria-label={t("web.library.health.moreFlagsAria", {
                      name: `\u2068${item.name}\u2069`,
                      count: extraFlags.length,
                    })}
                    onClick={() => {
                      toggleExpanded(item.id);
                    }}
                  >
                    {t("web.library.health.moreFlagsCount", {
                      count: extraFlags.length,
                    })}
                  </button>
                )}
              </div>
              {extraFlags.length > 0 && (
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
                      <span>{healthFlagReason(t, flag)}</span>
                    </li>
                  ))}
                </ul>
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
              applyFlag(undefined);
              applyFolder(undefined);
            }
          : undefined
      }
    />
  );

  const markAction = (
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
  );

  return (
    <article
      className={css.page}
      data-health-view=""
      data-phone={phone || undefined}
    >
      {phone && (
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
          {canBulkHere && hasEligible && !selecting && (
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
        {!phone && (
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
      {spaceBanner}
      <FrameOfflineNotice />
      {genuinelyEmpty ? (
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
      ) : (
        <>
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
                    label: activeFlagLabel,
                    count: format.number(activeFlagCount),
                  })}
                </Button>
                {activeFolder && (
                  <FilterChip
                    size="phone"
                    label={t("web.library.health.filterFolder")}
                    value={activeFolderName}
                    onClear={() => {
                      applyFolder(undefined);
                    }}
                  />
                )}
              </div>
            ) : (
              <ToggleChips variant="wrap" className={css.chips}>
                <ChoiceChip
                  pressed={effectiveFlag === undefined}
                  count={health.flagged}
                  onPressedChange={() => {
                    applyFlag(undefined);
                  }}
                >
                  {t("web.library.health.filterAll")}
                </ChoiceChip>
                {coreHealthFlags.map(({ id }) => (
                  <ChoiceChip
                    key={id}
                    pressed={effectiveFlag === id}
                    count={counts[id]}
                    onPressedChange={() => {
                      applyFlag(effectiveFlag === id ? undefined : id);
                    }}
                  >
                    {healthFlagLabel(t, id)}
                  </ChoiceChip>
                ))}
                {driftItems.length > 0 && (
                  <Menu>
                    <MenuTrigger
                      render={
                        <MoreFiltersChip
                          label={t("web.library.health.moreFilters")}
                          count={isDriftActive ? undefined : driftItems.length}
                        />
                      }
                    />
                    <MenuContent>
                      {driftItems.map(({ id, count }) => (
                        <MenuItem
                          key={id}
                          value={id}
                          onSelect={() => {
                            applyFlag(id);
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
                {isDriftActive && effectiveFlag && (
                  <FilterChip
                    label={healthFlagLabel(t, effectiveFlag)}
                    value={format.number(counts[effectiveFlag] ?? 0)}
                    onClear={() => {
                      applyFlag(undefined);
                    }}
                  />
                )}
                {activeFolder && (
                  <FilterChip
                    label={t("web.library.health.filterFolder")}
                    value={activeFolderName}
                    onClear={() => {
                      applyFolder(undefined);
                    }}
                  />
                )}
              </ToggleChips>
            )}
          </div>
          {phone && (
            <PhoneSheet open={filtersOpen} onOpenChange={setFiltersOpen}>
              <PhoneSheetContent
                title={t("web.library.health.filterSheetTitle")}
                finalFocus={() => filterButtonRef.current}
              >
                <div className={css.sheetList}>
                  <Button
                    variant={
                      effectiveFlag === undefined ? "secondary" : "ghost"
                    }
                    size="touch"
                    className={css.sheetChoice}
                    onClick={() => {
                      applyFlag(undefined);
                    }}
                  >
                    {t("web.library.health.flagWithCount", {
                      label: t("web.library.health.filterAll"),
                      count: format.number(health.flagged),
                    })}
                  </Button>
                  {coreHealthFlags.map(({ id }) => (
                    <Button
                      key={id}
                      variant={effectiveFlag === id ? "secondary" : "ghost"}
                      size="touch"
                      className={css.sheetChoice}
                      onClick={() => {
                        applyFlag(id);
                      }}
                    >
                      {t("web.library.health.flagWithCount", {
                        label: healthFlagLabel(t, id),
                        count: format.number(counts[id]),
                      })}
                    </Button>
                  ))}
                  {driftItems.map(({ id, count }) => (
                    <Button
                      key={id}
                      variant={effectiveFlag === id ? "secondary" : "ghost"}
                      size="touch"
                      className={css.sheetChoice}
                      onClick={() => {
                        applyFlag(id);
                      }}
                    >
                      {t("web.library.health.flagWithCount", {
                        label: healthFlagLabel(t, id),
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
          {completion && (
            <Notice tone="success" role="status">
              {completion}
            </Notice>
          )}
          <OutcomeLine outcome={outcome} />
          <section
            className={css.entries}
            aria-label={t("web.library.health.flaggedEntries")}
          >
            {phone && selecting && canBulkHere ? (
              <BulkActionBar
                variant="phone"
                selectedCount={selected.length}
                allSelected={allSelected}
                onCancel={cancelSelection}
                onToggleAll={toggleAll}
                actions={markAction}
              >
                {listMarkup}
              </BulkActionBar>
            ) : (
              listMarkup
            )}
          </section>
          {!phone && canBulkHere && (
            <BulkActionBar
              variant="docked"
              selectedCount={selected.length}
              actions={markAction}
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
                        activeFolder?.toLowerCase() ===
                        folder.path.toLowerCase();
                      return (
                        <button
                          key={folder.path}
                          type="button"
                          className={css.folder}
                          data-selected={isPicked || undefined}
                          onClick={() => {
                            applyFolder(isPicked ? undefined : folder.path);
                          }}
                        >
                          <span className={css.folderName}>{folder.name}</span>
                          <span className={css.folderTrack}>
                            <span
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
                                legend={false}
                                cells={false}
                              />
                            </span>
                          </span>
                          <span className={css.folderCount}>
                            {t("web.library.health.folderFlagCount", {
                              count: folderTotal,
                            })}
                          </span>
                        </button>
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
