"use client";

import { useLocale, useTranslations } from "#translator";
import { useFormats } from "@lorebay/ui/format";
import { FrameWebBase } from "../../../../shell/app-frame";
import { AddressStateView } from "../../../../shell/not-found/address-state-view";
import {
  sceneScopeKey,
  viewStateKey,
  type SceneNavigation,
} from "../../../../shell/route-navigation";
import type { GoalDecisionResult } from "../../goals/confirm-achieved/confirm-achieved-view";
import { Button } from "@lorebay/ui/button";
import { FrameOfflineNotice } from "../../../../shell/frame-offline-notice";
import { Checkbox, CheckboxIndicator } from "@lorebay/ui/checkbox";
import { Icon } from "@lorebay/ui/icon";
import { OutcomeLine } from "@lorebay/ui/outcome-line";
import {
  PhoneSheet,
  PhoneSheetAction,
  PhoneSheetContent,
} from "@lorebay/ui/phone-sheet";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectList,
  SelectTrigger,
  SelectValue,
} from "@lorebay/ui/select";
import { StackedBar } from "@lorebay/ui/stacked-bar";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import { ArrowLeft, FileText } from "lucide-react";
import { useContext, useEffect, useRef, useState, type ReactNode } from "react";
import { NoListMatches, PageListState } from "../../../../shell/state-view";
import { AgeLine } from "@lorebay/ui/age-line";
import {
  displayDate,
  entriesIn,
  entryAddress,
  levelsAt,
  syntheticRulesFolderId,
  totalReads,
  type Folder,
} from "../library/model";
import {
  folderHealth,
  healthCounts,
  healthDriftCounts,
  healthFlags,
  knowledgeAddress,
  type HealthDrift,
} from "./health-model";
import css from "./health-view.module.css";

function Filter({
  label,
  options,
  value,
  change,
  wrap,
}: {
  label: string;
  options: readonly { id: string; label: string }[];
  value: string;
  change: (value: string) => void;
  wrap?: boolean;
}) {
  return (
    <Select
      value={value}
      onValueChange={(next) => {
        if (typeof next === "string") change(next);
      }}
    >
      <SelectTrigger aria-label={label} className={css.filter} wrap={wrap}>
        <SelectValue className={css.filterValue}>
          {options.find(({ id }) => id === value)?.label}
        </SelectValue>
      </SelectTrigger>
      <SelectContent>
        <SelectList>
          {options.map(({ id, label: words }) => (
            <SelectItem key={id} value={id}>
              {words}
            </SelectItem>
          ))}
        </SelectList>
      </SelectContent>
    </Select>
  );
}

export interface HealthViewProps extends SceneNavigation {
  root: Folder;
  phone: boolean;
  canFix: boolean;
  asOf?: string;
  waits: readonly number[];
  changesByEntry: Readonly<Record<string, number>>;
  /** Current space role and drift counts supplied for this reader. */
  drift?: HealthDrift;
  onEntry: (entryId: string) => void;
  onBack: () => void;
  spaceBanner?: ReactNode;
  flag?: string;
  folder?: string;
  onFlagChange?: (flag: string) => void;
  onFolderChange?: (folder: string) => void;
  onMark: (
    entryIds: readonly string[],
    subject: {
      namespace: string;
      spaceId: string;
      operation: "mark_up_to_date";
    },
  ) => GoalDecisionResult | Promise<GoalDecisionResult>;
}

type MarkEntry = { id: string; key: string; cycle: string };
type MarkAttempt = {
  cycle: string;
  sending: boolean;
  outcome?: GoalDecisionResult;
};

function isMarkLocked(attempt: MarkAttempt | undefined, target: MarkEntry) {
  if (!attempt) return false;
  if (attempt.outcome) return attempt.outcome.kind !== "refused";
  return attempt.sending || attempt.cycle === target.cycle;
}

function useHealthMarks() {
  const claims = useRef(new Map<string, MarkAttempt>());
  const [attempts, setAttempts] = useState<ReadonlyMap<string, MarkAttempt>>(
    new Map(),
  );

  function submit(
    targets: readonly MarkEntry[],
    onMark: () => GoalDecisionResult | Promise<GoalDecisionResult>,
  ) {
    if (
      !targets.length ||
      targets.some((target) =>
        isMarkLocked(claims.current.get(target.key), target),
      )
    )
      return;
    for (const { key, cycle } of targets)
      claims.current.set(key, { cycle, sending: true });
    setAttempts(new Map(claims.current));

    async function send() {
      let outcome: GoalDecisionResult;
      try {
        outcome = await onMark();
      } catch {
        outcome = { kind: "unknown" };
      }
      for (const { key, cycle } of targets)
        claims.current.set(key, { cycle, sending: false, outcome });
      setAttempts(new Map(claims.current));
    }
    void send();
  }

  return { attempts, submit };
}

export function HealthView(props: HealthViewProps) {
  const frameBase = useContext(FrameWebBase);
  const [picked, setSelected] = useState<{
    key: string;
    ids: readonly string[];
  }>();
  const key = sceneScopeKey(props);
  const selected = picked?.key === key ? picked.ids : [];
  const scope = { ...props, webBase: props.webBase ?? frameBase };
  const marks = useHealthMarks();
  if (!knowledgeAddress(scope, "health"))
    return (
      <AddressStateView
        state="unknown"
        phone={props.phone}
        onBack={props.onBack}
      />
    );
  return (
    <HealthContents
      key={key}
      {...scope}
      canFix={
        props.canFix &&
        props.navigation.permissions?.has("write_content") === true
      }
      selected={selected}
      onSelected={(ids) => {
        setSelected({ key, ids });
      }}
      marks={marks}
    />
  );
}

const isolate = (value: string) => `\u2068${value}\u2069`;

function HealthContents({
  namespace,
  spaceId,
  flag: flagValue,
  folder: folderValue,
  onFlagChange,
  onFolderChange,
  selected,
  onSelected,
  marks,
  root,
  phone,
  canFix,
  asOf,
  waits,
  changesByEntry,
  drift,
  onEntry,
  onMark,
  onBack,
  spaceBanner,
}: HealthViewProps & {
  selected: readonly string[];
  onSelected: (ids: readonly string[]) => void;
  marks: ReturnType<typeof useHealthMarks>;
}) {
  const locale = useLocale();
  const t = useTranslations();
  const format = useFormats();
  const [localFlag, setFlag] = useState("all");
  const [localFolder, setFolder] = useState("all");
  const flag = flagValue ?? localFlag;
  const folder = folderValue ?? localFolder;
  const [filtersOpen, setFiltersOpen] = useState(false);
  const [headingOverflows, setHeadingOverflows] = useState(false);
  const heading = useRef<HTMLHeadingElement>(null);
  const filterButton = useRef<HTMLButtonElement>(null);

  useEffect(() => {
    const element = heading.current;
    if (!element) return;
    const fonts = element.ownerDocument.fonts;
    const measure = () => {
      setHeadingOverflows(element.scrollWidth > element.clientWidth);
    };
    const observer = new ResizeObserver(measure);
    observer.observe(element);
    fonts.addEventListener("loadingdone", measure);
    return () => {
      observer.disconnect();
      fonts.removeEventListener("loadingdone", measure);
    };
  }, []);

  const allEntries = entriesIn(root);
  const existingIds = new Set(
    allEntries
      .filter(({ removed, proposed }) => !removed && !proposed)
      .map(({ id }) => id),
  );
  const totals = healthCounts(allEntries, changesByEntry, existingIds, asOf);
  const driftTotals = healthDriftCounts(drift);
  const hasFlags = totals.some(({ count }) => count > 0);
  const needsCare = hasFlags || driftTotals.some(({ count }) => count > 0);
  const byFolder = folderHealth(root, changesByEntry, existingIds, asOf);
  const rules = byFolder.find(
    ({ folder }) => folder.id === syntheticRulesFolderId,
  );
  const ruleEntries = new Set(rules?.entries.map(({ id }) => id));
  const filteredEntries =
    folder === "all"
      ? allEntries
      : (byFolder.find(({ folder: item }) => item.id === folder)?.entries ??
        []);
  const selectedDue = flag === "due" && canFix;
  const flagged = [...filteredEntries]
    .sort((a, b) => totalReads(b) - totalReads(a))
    .flatMap((entry) =>
      healthCounts([entry], changesByEntry, existingIds, asOf)
        .filter(({ id, count }) => count && (flag === "all" || flag === id))
        .map((part) => ({ entry, part })),
    );
  const dueSelection = selectedDue
    ? flagged.flatMap(({ entry, part }) =>
        part.id === "due" && selected.includes(entry.id)
          ? [
              {
                id: entry.id,
                key: viewStateKey(namespace, spaceId, entry.id),
                cycle: viewStateKey(
                  entry.reviewBy,
                  entry.changedAt,
                  entry.markedUpToDateBy?.isoDate ??
                    entry.markedUpToDateBy?.date,
                ),
              },
            ]
          : [],
      )
    : [];
  const markLocked = dueSelection.some((target) =>
    isMarkLocked(marks.attempts.get(target.key), target),
  );
  const markOutcome = dueSelection
    .map((target) => {
      const attempt = marks.attempts.get(target.key);
      return attempt?.cycle === target.cycle || isMarkLocked(attempt, target)
        ? attempt?.outcome
        : undefined;
    })
    .find(
      (outcome) =>
        outcome && (outcome.kind !== "pending" || Boolean(outcome.message)),
    );
  const selectFlag = (value: string) => {
    setFlag(value);
    onFlagChange?.(value);
    onSelected([]);
  };
  const selectFolder = (value: string) => {
    setFolder(value);
    onFolderChange?.(value);
    onSelected([]);
  };
  const max = byFolder.reduce((max, { total }) => Math.max(max, total), 1);
  const filters = (
    <div className={css.filters} data-phone={phone || undefined}>
      <Filter
        label={t("web.library.health.filterFlag")}
        wrap
        options={[
          { id: "all", label: t("web.library.health.filterAllFlags") },
          ...healthFlags.map((part) => ({
            id: part.id,
            label: t("web.library.health.flagFilterLabel", { flag: part.id }),
          })),
        ]}
        value={flag}
        change={selectFlag}
      />
      <Filter
        label={t("web.library.health.filterFolder")}
        options={[
          { id: "all", label: t("web.library.health.filterAllFolders") },
          ...byFolder.map(({ folder: { id, name } }) => ({ id, label: name })),
        ]}
        value={folder}
        change={selectFolder}
      />
    </div>
  );
  return (
    <article
      className={css.page}
      data-health-view=""
      data-phone={phone || undefined}
    >
      {phone && needsCare && (
        <Button
          className={css.back}
          variant="ghost"
          size="touch"
          leadingIcon={ArrowLeft}
          onClick={onBack}
        >
          {t("web.library.health.backToKnowledge")}
        </Button>
      )}
      {needsCare && (
        <header className={css.title}>
          <h1 ref={heading} tabIndex={headingOverflows ? 0 : undefined}>
            {t("web.library.health.title")}
          </h1>
          <AgeLine hours={waits} phone={phone} />
        </header>
      )}
      {spaceBanner}
      <FrameOfflineNotice />
      {(hasFlags || driftTotals.length > 0) && (
        <dl className={css.totals}>
          {totals.map(({ id, count }) => (
            <div key={id}>
              <dt>{t("web.library.health.flagLabel", { flag: id })}</dt>
              <dd>{format.number(count)}</dd>
            </div>
          ))}
          {driftTotals.map(({ id, count }) => (
            <div key={id}>
              <dt>{t("web.library.health.driftLabel", { id })}</dt>
              <dd>{format.number(count)}</dd>
            </div>
          ))}
        </dl>
      )}
      {hasFlags && (
        <>
          <section
            className={css.folders}
            aria-label={t("web.library.health.byFolderAria")}
          >
            <h2>{t("web.library.health.byFolder")}</h2>
            {byFolder.map(({ folder: { id, name }, counts, total }) => (
              <div className={css.folder} key={id}>
                <strong>{name}</strong>
                <div>
                  <div
                    style={{
                      inlineSize: `${String((total / max) * 100)}%`,
                    }}
                  >
                    <StackedBar
                      name={name}
                      variant="state"
                      parts={counts.map((part) => ({
                        ...part,
                        label: t("web.library.health.flagLabel", {
                          flag: part.id,
                        }),
                      }))}
                      legend={false}
                      cells={false}
                    />
                  </div>
                </div>
                <span>
                  {counts
                    .filter(({ count }) => count)
                    .map(({ id: flagId, count }) =>
                      t("web.library.health.flagCount", {
                        flag: flagId,
                        count,
                      }),
                    )
                    .join(" · ")}
                </span>
              </div>
            ))}
          </section>
          <section className={css.entries}>
            <header>
              <h2>{t("web.library.health.flaggedEntries")}</h2>
              {phone ? (
                <Button
                  ref={filterButton}
                  className={css.filterButton}
                  type="button"
                  variant="secondary"
                  size="touch"
                  onClick={() => {
                    setFiltersOpen(true);
                  }}
                >
                  {t("web.library.health.filters")}
                </Button>
              ) : (
                filters
              )}
              {selectedDue && (
                <Button
                  className={css.markAction}
                  variant="primary"
                  size={phone ? "touch" : "lg"}
                  disabled={!dueSelection.length || markLocked}
                  onClick={() => {
                    const entries = dueSelection.map(({ id }) => id);
                    marks.submit(dueSelection, () =>
                      onMark(entries, {
                        namespace,
                        spaceId,
                        operation: "mark_up_to_date",
                      }),
                    );
                  }}
                >
                  {t("web.library.health.markUpToDate")}
                </Button>
              )}
              {phone && (
                <PhoneSheet open={filtersOpen} onOpenChange={setFiltersOpen}>
                  <PhoneSheetContent
                    title={t("web.library.health.filterSheetTitle")}
                    finalFocus={() => filterButton.current}
                  >
                    {filters}
                    <PhoneSheetAction
                      className={css.filterButton}
                      variant="primary"
                    >
                      {t("web.library.health.done")}
                    </PhoneSheetAction>
                  </PhoneSheetContent>
                </PhoneSheet>
              )}
            </header>
            <OutcomeLine outcome={markOutcome} />
            {flagged.length ? (
              <ul>
                {flagged.map(({ entry, part }) => {
                  const address = entryAddress(root, entry.id);
                  const folderName = ruleEntries.has(entry.id)
                    ? rules?.folder.name
                    : levelsAt(root, address?.path ?? []).at(-1)?.name;
                  const words =
                    part.id === "due"
                      ? t("web.library.health.reviewDatePassed")
                      : t("web.library.health.flagCount", {
                          flag: part.id,
                          count: part.count,
                        });
                  const reviewDate =
                    part.id === "due" && entry.reviewBy
                      ? t("web.library.health.dueWithDate", {
                          date: displayDate(locale, entry.reviewBy),
                        })
                      : undefined;
                  return (
                    <li key={`${entry.id}:${part.id}`}>
                      {selectedDue && (
                        <div className={css.selectSlot}>
                          <Checkbox
                            aria-label={t("web.library.health.selectEntry", {
                              name: isolate(entry.name),
                            })}
                            checked={selected.includes(entry.id)}
                            onCheckedChange={(checked) => {
                              onSelected(
                                checked
                                  ? [...new Set([...selected, entry.id])]
                                  : selected.filter((id) => id !== entry.id),
                              );
                            }}
                          >
                            <CheckboxIndicator />
                          </Checkbox>
                        </div>
                      )}
                      <button
                        type="button"
                        className={css.row}
                        data-health-row=""
                        onClick={() => {
                          onEntry(entry.id);
                        }}
                      >
                        <Icon icon={FileText} />
                        <span className={css.rowTitle}>
                          <strong>{entry.name}</strong>{" "}
                          <small>{folderName}</small>
                        </span>
                        <span
                          className={css.flag}
                          data-flag={part.tone}
                          title={reviewDate}
                        >
                          <i aria-hidden="true" />
                          {words}
                          {reviewDate && entry.reviewBy && (
                            <VisuallyHidden>
                              {" "}
                              · {displayDate(locale, entry.reviewBy)}
                            </VisuallyHidden>
                          )}
                        </span>
                      </button>
                    </li>
                  );
                })}
              </ul>
            ) : (
              <NoListMatches
                message={t("web.library.health.noMatches")}
                onClear={() => {
                  selectFlag("all");
                  selectFolder("all");
                }}
              />
            )}
          </section>
        </>
      )}
      {!needsCare && (
        <div className={css.emptyState}>
          <PageListState
            title={t("web.library.health.noneNeedCare")}
            line={t("web.library.health.noneNeedCareLine")}
            action={{
              label: t("web.library.health.backToKnowledge"),
              onClick: onBack,
            }}
          />
        </div>
      )}
    </article>
  );
}
