"use client";

import { FrameWebBase } from "../../../../shell/app-frame";
import { AddressStateView } from "../../../../shell/not-found/address-state-view";
import {
  sceneScopeKey,
  viewStateKey,
  type SceneNavigation,
} from "../../../../shell/route-navigation";
import {
  useGoalDecisionSubmission,
  type GoalDecisionResult,
} from "../../goals/confirm-achieved/confirm-achieved-view";
import { Button } from "@lorebay/ui/button";
import { Checkbox, CheckboxIndicator } from "@lorebay/ui/checkbox";
import { Icon } from "@lorebay/ui/icon";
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
import { useContext, useEffect, useRef, useState } from "react";
import { NoListMatches } from "../../../../shell/state-view";
import { AgeLine } from "@lorebay/ui/age-line";
import {
  displayDate,
  entriesIn,
  entryAddress,
  levelsAt,
  totalReads,
  type Folder,
} from "../library/model";
import {
  folderHealth,
  healthCounts,
  healthFlags,
  knowledgeAddress,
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
  onEntry: (entryId: string) => void;
  onBack: () => void;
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

export function HealthView(props: HealthViewProps) {
  const frameBase = useContext(FrameWebBase);
  const [picked, setSelected] = useState<{
    key: string;
    ids: readonly string[];
  }>();
  const key = sceneScopeKey(props);
  const selected = picked?.key === key ? picked.ids : [];
  const scope = { ...props, webBase: props.webBase ?? frameBase };
  const submission = useGoalDecisionSubmission(
    viewStateKey(key, ...selected.toSorted()),
  );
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
      submission={submission}
    />
  );
}

function HealthContents({
  namespace,
  spaceId,
  flag: flagValue,
  folder: folderValue,
  onFlagChange,
  onFolderChange,
  selected,
  onSelected,
  submission,
  root,
  phone,
  canFix,
  asOf,
  waits,
  changesByEntry,
  onEntry,
  onMark,
  onBack,
}: HealthViewProps & {
  selected: readonly string[];
  onSelected: (ids: readonly string[]) => void;
  submission: ReturnType<typeof useGoalDecisionSubmission>;
}) {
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
  const byFolder = folderHealth(root, changesByEntry, existingIds, asOf);
  const rules = byFolder.find(({ folder }) => folder.id === "rules");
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
  const dueSelection = selected.filter((id) =>
    flagged.some(({ entry }) => entry.id === id),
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
        label="Flag"
        wrap
        options={[
          { id: "all", label: "All flags" },
          ...healthFlags.map((part) => ({
            ...part,
            label: part.id === "due" ? part.filterLabel : part.label,
          })),
        ]}
        value={flag}
        change={selectFlag}
      />
      <Filter
        label="Folder"
        options={[
          { id: "all", label: "All folders" },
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
      {phone && (
        <Button
          className={css.back}
          variant="ghost"
          size="touch"
          leadingIcon={ArrowLeft}
          onClick={onBack}
        >
          Back to Knowledge
        </Button>
      )}
      <header className={css.title}>
        <h1 ref={heading} tabIndex={headingOverflows ? 0 : undefined}>
          Knowledge health
        </h1>
        <AgeLine hours={waits} phone={phone} />
      </header>
      {totals.some(({ count }) => count) ? (
        <>
          <dl className={css.totals}>
            {totals.map(({ id, label, count }) => (
              <div key={id}>
                <dt>{label}</dt>
                <dd>{count}</dd>
              </div>
            ))}
          </dl>
          <section className={css.folders} aria-label="Flags by folder">
            <h2>By folder</h2>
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
                      parts={counts}
                      legend={false}
                      cells={false}
                    />
                  </div>
                </div>
                <span>
                  {counts
                    .filter(({ count }) => count)
                    .map(
                      ({ label, singular, count }) =>
                        `${String(count)} ${count === 1 ? singular : label.toLowerCase()}`,
                    )
                    .join(" · ")}
                </span>
              </div>
            ))}
          </section>
          <section className={css.entries}>
            <header>
              <h2>Flagged entries</h2>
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
                  Filters
                </Button>
              ) : (
                filters
              )}
              {selectedDue && (
                <Button
                  className={css.markAction}
                  variant="primary"
                  size={phone ? "touch" : "lg"}
                  disabled={!dueSelection.length || submission.pending}
                  onClick={() => {
                    const entries = [...new Set(dueSelection)];
                    submission.submit(() =>
                      onMark(entries, {
                        namespace,
                        spaceId,
                        operation: "mark_up_to_date",
                      }),
                    );
                  }}
                >
                  Mark up to date
                </Button>
              )}
              {phone && (
                <PhoneSheet open={filtersOpen} onOpenChange={setFiltersOpen}>
                  <PhoneSheetContent
                    title="Filter flagged entries"
                    finalFocus={() => filterButton.current}
                  >
                    {filters}
                    <PhoneSheetAction
                      className={css.filterButton}
                      variant="primary"
                    >
                      Done
                    </PhoneSheetAction>
                  </PhoneSheetContent>
                </PhoneSheet>
              )}
            </header>
            {submission.outcome?.message && (
              <p role="status">{submission.outcome.message}</p>
            )}
            {flagged.length ? (
              <ul>
                {flagged.map(({ entry, part }) => {
                  const address = entryAddress(root, entry.id);
                  const folderName = ruleEntries.has(entry.id)
                    ? rules?.folder.name
                    : levelsAt(root, address?.path ?? []).at(-1)?.name;
                  const words =
                    part.id === "due"
                      ? "Review date passed"
                      : `${String(part.count)} ${part.count === 1 ? part.singular : part.label.toLowerCase()}`;
                  const reviewDate =
                    part.id === "due" && entry.reviewBy
                      ? `${words} · ${displayDate(entry.reviewBy)}`
                      : undefined;
                  return (
                    <li key={`${entry.id}:${part.id}`}>
                      {selectedDue && (
                        <div className={css.selectSlot}>
                          <Checkbox
                            aria-label={`Select ${entry.name} to mark up to date`}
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
                              · {displayDate(entry.reviewBy)}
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
                message="No entries match these filters."
                onClear={() => {
                  selectFlag("all");
                  selectFolder("all");
                }}
              />
            )}
          </section>
        </>
      ) : (
        <p role="status">No entries need care.</p>
      )}
    </article>
  );
}
