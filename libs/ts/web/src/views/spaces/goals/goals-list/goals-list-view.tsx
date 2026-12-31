"use client";

import { useLocale, useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import { CapabilityLine } from "@lorebay/ui/capability-line";
import { CheckPipsBar } from "@lorebay/ui/check-pips";
import { DisplayMenu, useDisplayChoice } from "@lorebay/ui/display-menu";
import type { FilterField, FilterSelections } from "@lorebay/ui/filter-bar";
import { formats, matchesFoldedText, useFormats } from "@lorebay/ui/format";
import { GroupedListRow } from "@lorebay/ui/grouped-list";
import { Icon } from "@lorebay/ui/icon";
import { IconButton } from "@lorebay/ui/icon-button";
import { Notice } from "@lorebay/ui/notice";
import {
  PhoneSheet,
  PhoneSheetAction,
  PhoneSheetContent,
} from "@lorebay/ui/phone-sheet";
import { Skeleton } from "@lorebay/ui/skeleton";
import { ListToolbar } from "@lorebay/ui/space-list";
import {
  CalendarRange,
  Ellipsis,
  List,
  Pause,
  Plus,
  SlidersHorizontal,
} from "lucide-react";
import {
  useContext,
  useRef,
  useState,
  type ComponentProps,
  type ReactNode,
} from "react";
import { isReleased } from "../../../../capabilities";
import { FrameWebBase, PhoneHeaderActions } from "../../../../shell/app-frame";
import {
  NamedOrderMotion,
  useNamedOrderMotion,
} from "../../../../shell/list-motion";
import { AddressStateView } from "../../../../shell/not-found/address-state-view";
import {
  sceneRouteHref,
  sceneScopeKey,
  type SceneNavigation,
} from "../../../../shell/route-navigation";
import { OfflineNotice, PageListState } from "../../../../shell/state-view";
import { useWebSettings } from "../../../../shell/web-settings";
import { goalDate } from "../goal-page/goal-model";
import {
  GoalSetupView,
  type GoalSetupDraft,
} from "../new-goal/goal-setup-view";
import {
  goalDaysLate,
  goalHealthOrder,
  goalLastChange,
  scopedGoalRequest,
  sortGoals,
  type GoalListGoal,
} from "./goals-list-model";
import { GoalsTimeline } from "./goals-timeline";
import {
  goalBarProps,
  goalCadenceWord,
  goalDaysLateWord,
  goalRowWords,
  healthLabel,
  type GoalRowWord,
} from "./goal-words";
import css from "./goals-list-view.module.css";

export type GoalListAddress = {
  query: string;
  filters: FilterSelections;
  sort?: string;
  page: number;
  mode?: "list" | "timeline";
};

export type GoalListDialog = { kind: "create" };

export interface GoalsListViewProps extends SceneNavigation {
  phone: boolean;
  space: string;
  reader: string;
  readerId: string;
  goals: readonly GoalListGoal[];
  /** ISO day the list and Timeline treat as Today. */
  today?: string;
  address: GoalListAddress;
  state?:
    | "ready"
    | "loading"
    | "offline"
    | "offline-empty"
    | "error"
    | "unknown"
    | "no-access";
  blockedReason?: string;
  readOnlyNotice?: ReactNode;
  spaceBanner?: ReactNode;
  dialog?: GoalListDialog;
  notice?: string;
  create?: Pick<
    ComponentProps<typeof GoalSetupView>,
    | "ownerId"
    | "today"
    | "members"
    | "initialKind"
    | "repeats"
    | "allowRepeating"
    | "showBudgetUnit"
    | "showSettings"
    | "pending"
    | "serverErrors"
    | "serverErrorsVersion"
    | "submitError"
    | "onClearServerError"
  >;
  onAddress: (address: GoalListAddress) => void;
  onDialog: (dialog?: GoalListDialog) => void;
  onOpenGoal: (goal: GoalListGoal) => void;
  onCreate: (draft: GoalSetupDraft) => void;
  onRetry: () => void;
  onBack?: () => void;
}

const presets = ["Waiting on people", "Mine", "Repeating", "Finished"] as const;
const states = ["Active", "Achieved", "Dropped"] as const;
const allowedDesktopViews = ["list", "timeline"] as const;
const allowedListOnlyViews = ["list"] as const;
const allowedSorts = ["urgency", "deadline"] as const;
const defaultChoice = {
  view: "list",
  sort: "urgency",
  facts: {
    owner: false,
    lastChange: false,
    finished: false,
  },
};

const presetKeys = {
  "Waiting on people": "web.goalPages.words.groupWaitingOnPeople",
  Mine: "web.goalPages.words.presetMine",
  Repeating: "web.goalPages.words.presetRepeating",
  Finished: "web.goalPages.words.groupFinished",
} as const;

const stateKeys = {
  Active: "web.goalPages.words.stateActive",
  Achieved: "web.goalPages.words.healthAchieved",
  Dropped: "web.goalPages.words.healthDropped",
  Proposed: "web.goalPages.words.healthProposed",
} as const;

function normalizeSort(value: string | undefined): "urgency" | "deadline" {
  if (value === "deadline" || value === "Nearest deadline") return "deadline";
  return "urgency";
}

function localToday(): string {
  const now = new Date();
  const year = String(now.getFullYear());
  const month = String(now.getMonth() + 1).padStart(2, "0");
  const day = String(now.getDate()).padStart(2, "0");
  return `${year}-${month}-${day}`;
}

function WordBadge({ word }: { word: GoalRowWord }) {
  return (
    <span className={css.rowWord} data-tone={word.tone}>
      {word.dot && (
        <span
          className={css.wordDot}
          data-tone={word.tone}
          aria-hidden="true"
        />
      )}
      <span>{word.text}</span>
    </span>
  );
}

export function GoalsListView(props: GoalsListViewProps) {
  const t = useTranslations();
  const frameBase = useContext(FrameWebBase);
  const base = props.webBase ?? frameBase;
  const { spaceId } = props;
  const back = sceneRouteHref(base, props, "space") ? props.onBack : undefined;
  if (!sceneRouteHref(base, props, "goals")) {
    return (
      <AddressStateView
        state="no-access"
        phone={props.phone}
        backLabel={t("web.goalPages.systemState.backToSpaces")}
        onBack={back}
      />
    );
  }
  const goals = props.goals.filter(
    (goal) => goal.id && goal.spaceId === spaceId,
  );
  return (
    <ScopedGoalsList
      key={sceneScopeKey(props)}
      {...props}
      webBase={base}
      goals={goals}
      onBack={back}
    />
  );
}

function ScopedGoalsList({
  namespace,
  spaceId,
  spaceSlug,
  webBase = "",
  navigation,
  phone,
  reader,
  readerId,
  goals,
  today,
  address,
  state = "ready",
  blockedReason,
  readOnlyNotice,
  spaceBanner,
  dialog,
  notice,
  create,
  onAddress,
  onDialog,
  onOpenGoal,
  onCreate,
  onRetry,
  onBack,
}: GoalsListViewProps) {
  const t = useTranslations();
  const locale = useLocale();
  const format = useFormats();
  const dateFmt = formats(locale, "UTC");
  const settings = useWebSettings();
  const pageSize = settings.lists.rows;
  const searchAfter = settings.lists.searchAfter;

  const timelineReleased = isReleased("goals_timeline", navigation.released);
  const [choice, updateChoice, resetChoice] = useDisplayChoice({
    listKind: phone ? "goals.phone" : "goals",
    person: readerId,
    defaults: defaultChoice,
    allowedViews: timelineReleased ? allowedDesktopViews : allowedListOnlyViews,
    allowedSorts,
  });

  const [phoneMoreOpen, setPhoneMoreOpen] = useState(false);
  const [displayOpen, setDisplayOpen] = useState(false);
  const [searchFocused, setSearchFocused] = useState(false);
  const pendingSheetRef = useRef<"display" | "create" | undefined>(undefined);
  const moreOriginRef = useRef<HTMLButtonElement>(null);

  const effectiveView: "list" | "timeline" = timelineReleased
    ? address.mode === "timeline"
      ? "timeline"
      : address.mode === "list"
        ? "list"
        : choice.view === "timeline"
          ? "timeline"
          : "list"
    : "list";
  const effectiveSort = normalizeSort(address.sort ?? choice.sort);

  const hasSearchQuery = Boolean(address.query.trim());
  const hasActiveFilters = Object.values(address.filters).some(
    (values) => values.length > 0,
  );
  const narrowed = hasSearchQuery || hasActiveFilters;
  const long = goals.length > searchAfter;
  const [wasLong, setWasLong] = useState(long);
  if (long && !wasLong) setWasLong(true);

  const {
    list: orderList,
    intent: orderIntent,
    select: selectOrder,
  } = useNamedOrderMotion(effectiveSort);

  if (state === "unknown" || state === "no-access") {
    return (
      <AddressStateView
        state={state}
        phone={phone}
        backLabel={t("web.goalPages.systemState.backToSpaces")}
        onBack={onBack}
      />
    );
  }
  if (state === "offline-empty") {
    return <AddressStateView state="offline" phone={phone} onRetry={onRetry} />;
  }
  if (state === "loading") {
    return (
      <section
        className={css.page}
        data-space-phone={phone || undefined}
        data-view="list"
      >
        <div className={css.column}>
          {phone ? (
            <h1 className={css.visuallyHidden}>
              {t("web.goalPages.list.title")}
            </h1>
          ) : (
            <header className={css.header}>
              <h1 className={css.title}>{t("web.goalPages.list.title")}</h1>
            </header>
          )}
          <div
            className={css.loadingSheet}
            role="status"
            aria-busy="true"
            aria-label={t("web.goalPages.list.loading")}
          >
            {[1, 2, 3, 4].map((row) => (
              <div key={row} className={css.loadingRow}>
                <Skeleton shape="text" />
              </div>
            ))}
          </div>
        </div>
      </section>
    );
  }

  const offline = state === "offline";
  const mayWrite = navigation.permissions?.has("write_content");
  const restriction = offline
    ? t("web.goalPages.list.offline")
    : (blockedReason ??
      (!mayWrite ? t("web.goalPages.list.readOnly") : undefined));
  const unavailable = state !== "ready" || restriction !== undefined;
  const showCreate = !!create && !dialog && !unavailable;
  const scope = { namespace, spaceId, spaceSlug, navigation };
  const resolvedToday = today ?? create?.today ?? localToday();
  const dateReference =
    resolvedToday ||
    goals.find(({ due }) => due && /^\d{4}-\d{2}-\d{2}/u.test(due))?.due ||
    "2000-01-01";

  const { query, page, filters } = address;
  const stateFilter = filters.state ?? [];
  const viewFilter = filters.view?.at(-1);
  const finishedFilterOn =
    viewFilter === "Finished" ||
    stateFilter.includes("Achieved") ||
    stateFilter.includes("Dropped");
  const showFinished = Boolean(choice.facts.finished) || finishedFilterOn;

  const isError = state === "error";
  const isEmpty = !isError && goals.length === 0;
  const timeline =
    timelineReleased && !isError && !isEmpty && effectiveView === "timeline";

  const phoneAlsoShow: "nothing" | "owner" | "lastChange" = choice.facts.owner
    ? "owner"
    : choice.facts.lastChange
      ? "lastChange"
      : "nothing";

  const displayChanged =
    effectiveView !== "list" ||
    effectiveSort !== "urgency" ||
    Boolean(choice.facts.owner) ||
    Boolean(choice.facts.lastChange) ||
    Boolean(choice.facts.finished);

  function matches(goal: GoalListGoal, selections: FilterSelections) {
    if (
      query.trim() &&
      ![goal.key, goal.title, goal.reason, goal.owner, goal.agent?.name].some(
        (value) => value !== undefined && matchesFoldedText(value, query),
      )
    ) {
      return false;
    }
    const view = selections.view?.at(-1);
    const recordState =
      goal.finished ?? (goal.health === "Proposed" ? "Proposed" : "Active");
    if (selections.owner?.length && !selections.owner.includes(goal.ownerId))
      return false;
    if (
      selections.health?.length &&
      (!goal.health || !selections.health.includes(goal.health))
    )
      return false;
    if (selections.state?.length && !selections.state.includes(recordState))
      return false;
    if (view) {
      if (view === "Mine") return goal.ownerId === readerId;
      if (view === "Repeating")
        return goal.kind === "standing" || Boolean(goal.period);
      if (view === "Finished") return Boolean(goal.finished);
      if (view === "Waiting on people") {
        return (
          !goal.finished &&
          (goal.health === "Proposed" ||
            goal.health === "Blocked goal" ||
            Boolean(goal.awaitingConfirmation) ||
            Boolean(goal.request && goal.request.kind !== "approval"))
        );
      }
    }
    return true;
  }

  function selectionIncludesFinished(selections: FilterSelections) {
    const view = selections.view?.at(-1);
    const stateSel = selections.state ?? [];
    return (
      Boolean(choice.facts.finished) ||
      view === "Finished" ||
      stateSel.includes("Achieved") ||
      stateSel.includes("Dropped")
    );
  }

  function countMatches(selections: FilterSelections) {
    const includeFinished = selectionIncludesFinished(selections);
    return goals.filter(
      (goal) =>
        (includeFinished || !goal.finished) && matches(goal, selections),
    ).length;
  }

  const allMatching = goals.filter((goal) => matches(goal, filters));
  const visibleGoals = allMatching.filter(
    (goal) => showFinished || !goal.finished,
  );
  const onlyFinishedHidden =
    !isError &&
    !isEmpty &&
    !narrowed &&
    !showFinished &&
    goals.length > 0 &&
    goals.every((goal) => Boolean(goal.finished));

  const sorted = sortGoals(visibleGoals, {
    readerId,
    today: resolvedToday,
    reference: dateReference,
    sort: effectiveSort,
    compare: format.compare,
  });

  const isNoMatch =
    !isError && !isEmpty && !onlyFinishedHidden && sorted.length === 0;
  const showToolbar =
    !isError && !isEmpty && (wasLong || narrowed || searchFocused);
  const showFilters = wasLong || hasActiveFilters;

  function filterField<T extends string>(
    id: string,
    label: string,
    values: readonly T[],
    labelOf?: (value: T) => string,
  ) {
    return {
      id,
      label,
      options: values.map((value) => ({
        value,
        label: labelOf?.(value),
        count: countMatches({ ...filters, [id]: [value] }),
      })),
    };
  }

  const ownerById = new Map(
    goals.map(({ ownerId, owner }) => [ownerId, owner]),
  );
  const ownerLabel = t("web.goalPages.list.fieldOwner");
  const ownerField: FilterField =
    ownerById.size <= 10
      ? filterField(
          "owner",
          ownerLabel,
          [...ownerById.keys()],
          (id) => ownerById.get(id) ?? id,
        )
      : {
          id: "owner",
          label: ownerLabel,
          single: true,
          options: (filters.owner ?? []).map((value) => ({
            value,
            label: ownerById.get(value) ?? value,
          })),
          find: {
            label: t("web.goalPages.list.ownerFind.label"),
            loading: t("web.goalPages.list.ownerFind.loading"),
            more: t("web.goalPages.list.ownerFind.more"),
            none: () => t("web.goalPages.list.ownerFind.none"),
            failed: t("web.goalPages.list.ownerFind.failed"),
            load: (words) => {
              const limit = 8;
              const matches = [...ownerById.entries()]
                .filter(([, name]) => matchesFoldedText(name, words))
                .sort((a, b) => format.compare(a[1], b[1]));
              return Promise.resolve({
                items: matches.slice(0, limit).map(([value, label]) => ({
                  value,
                  label,
                })),
                hasMore: matches.length > limit,
              });
            },
          },
        };
  const filterFields = [
    ...(phone && ownerField.find ? [ownerField] : []),
    filterField("view", t("web.goalPages.list.fieldView"), presets, (value) =>
      t(presetKeys[value]),
    ),
    filterField(
      "state",
      t("web.goalPages.list.fieldState"),
      [...states, "Proposed"] as const,
      (value) => t(stateKeys[value]),
    ),
    filterField(
      "health",
      t("web.goalPages.list.fieldHealth"),
      goalHealthOrder,
      (value) => healthLabel(t, value),
    ),
    ...(!phone || !ownerField.find ? [ownerField] : []),
  ];

  const viewChoices = timelineReleased
    ? {
        options: [
          { id: "list", label: t("web.goalPages.list.viewList") },
          { id: "timeline", label: t("web.goalPages.list.viewTimeline") },
        ],
        value: effectiveView,
        onChange: (next: string) => {
          const mode = next === "timeline" ? "timeline" : "list";
          updateChoice({ view: mode });
          onAddress({ ...address, mode, page: 0 });
        },
      }
    : undefined;

  const sortChoices =
    phone && timeline
      ? undefined
      : {
          options: [
            { id: "urgency", label: t("web.goalPages.words.sortMostUrgent") },
            {
              id: "deadline",
              label: t("web.goalPages.words.sortNearestDeadline"),
            },
          ],
          value: effectiveSort,
          onChange: (next: string) => {
            const nextSort = normalizeSort(next);
            selectOrder(nextSort);
            updateChoice({ sort: nextSort });
            onAddress({ ...address, sort: nextSort, page: 0 });
          },
        };

  const desktopFacts = [
    {
      id: "owner",
      label: t("web.goalPages.list.fieldOwner"),
      shown: Boolean(choice.facts.owner),
    },
    {
      id: "lastChange",
      label: t("web.goalPages.list.factLastChange"),
      shown: Boolean(choice.facts.lastChange),
    },
    {
      id: "finished",
      label: t("web.goalPages.list.factAchievedAndDropped"),
      shown: Boolean(choice.facts.finished),
    },
  ];

  const alsoShowOptions = [
    { id: "nothing", label: t("web.goalPages.list.alsoShowNothing") },
    { id: "owner", label: t("web.goalPages.list.fieldOwner") },
    { id: "lastChange", label: t("web.goalPages.list.factLastChange") },
  ];

  const handleResetDisplay = () => {
    resetChoice();
    onAddress({
      ...address,
      sort: undefined,
      mode: undefined,
      page: 0,
    });
  };

  const displayControl = (
    <DisplayMenu
      presentation={phone ? "sheet" : "popover"}
      open={phone ? displayOpen : undefined}
      onOpenChange={phone ? setDisplayOpen : undefined}
      finalFocus={phone ? () => moreOriginRef.current : undefined}
      views={!phone ? viewChoices : undefined}
      sorts={sortChoices}
      alsoShow={
        phone
          ? {
              options: alsoShowOptions,
              value: phoneAlsoShow,
              onChange: (next) => {
                updateChoice({
                  facts: {
                    owner: next === "owner",
                    lastChange: next === "lastChange",
                  },
                });
              },
            }
          : undefined
      }
      facts={
        phone
          ? [
              {
                id: "finished",
                label: t("web.goalPages.list.factAchievedAndDropped"),
                shown: Boolean(choice.facts.finished),
              },
            ]
          : desktopFacts
      }
      onFactChange={(id, shown) => {
        updateChoice({ facts: { [id]: shown } });
      }}
      changed={displayChanged}
      onReset={handleResetDisplay}
    />
  );

  const phoneMoreSheet = phone && !isError && !isEmpty && (
    <>
      <PhoneHeaderActions>
        <IconButton
          ref={moreOriginRef}
          icon={Ellipsis}
          label={t("web.goalPages.list.listOptions")}
          aria-haspopup="dialog"
          onClick={() => {
            setPhoneMoreOpen(true);
          }}
        />
      </PhoneHeaderActions>
      <PhoneSheet
        open={phoneMoreOpen}
        onOpenChange={(nextOpen) => {
          setPhoneMoreOpen(nextOpen);
          if (!nextOpen && pendingSheetRef.current) {
            const next = pendingSheetRef.current;
            pendingSheetRef.current = undefined;
            requestAnimationFrame(() => {
              if (next === "display") setDisplayOpen(true);
              else onDialog({ kind: "create" });
            });
          }
        }}
      >
        <PhoneSheetContent
          variant="anchored"
          title={t("web.goalPages.list.listOptions")}
          finalFocus={() => moreOriginRef.current}
        >
          {showCreate && (
            <PhoneSheetAction
              icon={Plus}
              onClick={() => {
                pendingSheetRef.current = "create";
              }}
            >
              {t("web.goalPages.list.newGoal")}
            </PhoneSheetAction>
          )}
          {timelineReleased && (
            <PhoneSheetAction
              icon={timeline ? List : CalendarRange}
              onClick={() => {
                const next = timeline ? "list" : "timeline";
                setPhoneMoreOpen(false);
                updateChoice({ view: next });
                onAddress({ ...address, mode: next, page: 0 });
              }}
            >
              {timeline
                ? t("web.goalPages.list.viewList")
                : t("web.goalPages.list.viewTimeline")}
            </PhoneSheetAction>
          )}
          <PhoneSheetAction
            icon={SlidersHorizontal}
            onClick={() => {
              pendingSheetRef.current = "display";
            }}
          >
            {t("web.goalPages.list.display")}
          </PhoneSheetAction>
        </PhoneSheetContent>
      </PhoneSheet>
    </>
  );

  function formatDateValue(goal: GoalListGoal): {
    text?: string;
    late?: boolean;
  } {
    if (goal.finished) {
      const finishedDay = goalDate(goal.finishedOn ?? goal.due, dateReference);
      return {
        text: finishedDay
          ? dateFmt.monthDay(finishedDay)
          : (goal.finishedOn ?? goal.due),
      };
    }
    if (goal.period) {
      return { text: goalCadenceWord(t, goal.period) };
    }
    const daysLate = goalDaysLate(goal, resolvedToday, dateReference);
    if (daysLate > 0) {
      return { text: goalDaysLateWord(t, daysLate), late: true };
    }
    const dueDay = goalDate(goal.due, dateReference);
    return { text: dueDay ? dateFmt.monthDay(dueDay) : goal.due };
  }

  function renderGoalRow(goal: GoalListGoal) {
    const href = sceneRouteHref(webBase, scope, "goal", goal.key);
    const daysLate = goalDaysLate(goal, resolvedToday, dateReference);
    const words = goalRowWords(t, goal, readerId, daysLate, { phone });
    const bar = goalBarProps(goal);
    const hasPips = bar.states.length > 0;
    const checksTally =
      !hasPips && goal.checksSummary && goal.checksSummary.total > 0
        ? t("web.goalPages.page.checksValue", {
            passed: goal.checksSummary.passed,
            total: goal.checksSummary.total,
          })
        : undefined;
    const hasBar = hasPips || Boolean(checksTally);
    const dateInfo = formatDateValue(goal);
    const lastChange = goalLastChange(goal);
    const onOpen = href
      ? () => {
          onOpenGoal(goal);
        }
      : undefined;

    if (phone) {
      const extraFact =
        phoneAlsoShow === "owner"
          ? goal.owner
          : phoneAlsoShow === "lastChange"
            ? lastChange
            : undefined;
      const word = words[0];
      const request = scopedGoalRequest(goal);
      const showBlockedIcon =
        !goal.finished &&
        (goal.health === "Blocked goal" || request?.kind === "blocked") &&
        word?.text !== t("web.goalPages.list.blocked");
      return (
        <li key={goal.id} className={css.listItem} data-row-id={goal.id}>
          <GroupedListRow
            className={css.phoneRow}
            href={href}
            onOpen={onOpen}
            title={
              <span className={css.phoneStack}>
                <span className={css.phoneTop}>
                  <span className={css.phoneTitle} dir="auto">
                    {goal.title}
                  </span>
                  {(word || showBlockedIcon) && (
                    <span className={css.phoneTrailing}>
                      {showBlockedIcon && (
                        <Icon
                          icon={Pause}
                          className={css.blockedIcon}
                          label={t("web.goalPages.list.blocked")}
                        />
                      )}
                      {word && <WordBadge word={word} />}
                    </span>
                  )}
                </span>
                {extraFact && (
                  <span className={css.phoneExtra} dir="auto">
                    {extraFact}
                  </span>
                )}
                {(hasBar || dateInfo.text) && (
                  <span className={css.phoneBottom}>
                    {hasBar && (
                      <span className={css.phoneBar}>
                        {hasPips ? (
                          <CheckPipsBar states={bar.states} unit={bar.unit} />
                        ) : (
                          <span className={css.rowTally}>{checksTally}</span>
                        )}
                      </span>
                    )}
                    {dateInfo.text && (
                      <span
                        className={css.phoneDate}
                        data-late={dateInfo.late || undefined}
                        dir="auto"
                      >
                        {dateInfo.text}
                      </span>
                    )}
                  </span>
                )}
              </span>
            }
          />
        </li>
      );
    }

    const facts: ReactNode[] = [];
    if (choice.facts.owner && goal.owner) {
      facts.push(
        <span key="owner" className={css.rowFact} dir="auto">
          {goal.owner}
        </span>,
      );
    }
    if (choice.facts.lastChange && lastChange) {
      facts.push(
        <span key="lastChange" className={css.rowFact} dir="auto">
          {lastChange}
        </span>,
      );
    }

    return (
      <li key={goal.id} className={css.listItem} data-row-id={goal.id}>
        <GroupedListRow
          className={css.row}
          layout="fit"
          href={href}
          onOpen={onOpen}
          title={
            <span className={css.rowTitle} dir="auto">
              {goal.title}
            </span>
          }
          facts={facts.length > 0 ? facts : undefined}
          reason={
            words.length > 0 ? (
              <span className={css.rowWords}>
                {words.map((word) => (
                  <WordBadge key={word.text} word={word} />
                ))}
              </span>
            ) : undefined
          }
          trailing={
            hasBar || dateInfo.text ? (
              <span className={css.rowTrailing}>
                {hasBar && (
                  <span className={css.rowBar}>
                    {hasPips ? (
                      <CheckPipsBar states={bar.states} unit={bar.unit} />
                    ) : (
                      <span className={css.rowTally}>{checksTally}</span>
                    )}
                  </span>
                )}
                {dateInfo.text && (
                  <span
                    className={css.rowDate}
                    data-late={dateInfo.late || undefined}
                    dir="auto"
                  >
                    {dateInfo.text}
                  </span>
                )}
              </span>
            ) : undefined
          }
        />
      </li>
    );
  }

  const clampedPage = Math.min(
    page,
    Math.max(0, Math.ceil(sorted.length / pageSize) - 1),
  );
  const startIndex = clampedPage * pageSize;
  const pagedGoals = sorted.slice(startIndex, startIndex + pageSize);

  const listBody = (
    <div ref={orderList}>
      {phone ? (
        <ul className={css.list} role="list">
          {pagedGoals.map(renderGoalRow)}
        </ul>
      ) : (
        <div className={css.sheet}>
          <ul className={css.list} role="list">
            {pagedGoals.map(renderGoalRow)}
          </ul>
        </div>
      )}
      {sorted.length > pageSize && (
        <nav
          className={css.pagination}
          aria-label={t("web.goalPages.list.pagesLabel")}
        >
          <Button
            disabled={!startIndex}
            onClick={() => {
              onAddress({ ...address, page: clampedPage - 1 });
            }}
          >
            {t("web.goalPages.list.previous")}
          </Button>
          <span role="status">
            {t("web.goalPages.list.pageRange", {
              start: startIndex + 1,
              end: Math.min(startIndex + pageSize, sorted.length),
              total: sorted.length,
            })}
          </span>
          <Button
            disabled={startIndex + pageSize >= sorted.length}
            onClick={() => {
              onAddress({ ...address, page: clampedPage + 1 });
            }}
          >
            {t("web.goalPages.list.next")}
          </Button>
        </nav>
      )}
    </div>
  );

  return (
    <section
      data-section-search=""
      className={css.page}
      data-space-phone={phone || undefined}
      data-view={timeline ? "timeline" : "list"}
    >
      {phoneMoreSheet}
      {phone && !isError && !isEmpty && displayControl}
      <div className={css.column}>
        {blockedReason && !offline && readOnlyNotice && (
          <div className={css.readOnlyBanner}>{readOnlyNotice}</div>
        )}
        {!isError &&
          !isEmpty &&
          (phone ? (
            <h1 className={css.visuallyHidden}>
              {t("web.goalPages.list.title")}
            </h1>
          ) : (
            <header className={css.header}>
              <h1 className={css.title}>{t("web.goalPages.list.title")}</h1>
              <div className={css.headerActions}>
                {displayControl}
                {showCreate && (
                  <Button
                    size="md"
                    leadingIcon={Plus}
                    variant="primary"
                    disabled={unavailable}
                    onClick={() => {
                      onDialog({ kind: "create" });
                    }}
                  >
                    {t("web.goalPages.list.newGoal")}
                  </Button>
                )}
              </div>
            </header>
          ))}
        {!isError && spaceBanner}
        {offline && <OfflineNotice onRetry={onRetry} />}
        {blockedReason && !offline && !readOnlyNotice && (
          <CapabilityLine cause="read-only" className={css.readOnlyLine}>
            {blockedReason}
          </CapabilityLine>
        )}
        {notice && (
          <Notice tone="success" role="status">
            {notice}
          </Notice>
        )}
        {showToolbar && (
          <div
            className={css.toolbar}
            onFocusCapture={() => {
              setSearchFocused(true);
            }}
            onBlurCapture={(event) => {
              if (
                !(event.relatedTarget instanceof Node) ||
                !event.currentTarget.contains(event.relatedTarget)
              ) {
                setSearchFocused(false);
              }
            }}
          >
            <ListToolbar
              phone={phone}
              immediatePhone
              label={t("web.goalPages.list.searchGoals")}
              query={query}
              onQueryChange={(nextQuery) => {
                onAddress({ ...address, query: nextQuery, page: 0 });
              }}
              fields={showFilters ? filterFields : undefined}
              filters={filters}
              onFiltersChange={(nextFilters) => {
                onAddress({ ...address, filters: nextFilters, page: 0 });
              }}
              getResultCount={countMatches}
            />
          </div>
        )}

        {isError ? (
          <div className={css.centeredState}>
            <PageListState
              pose="error"
              title={t("web.goalPages.list.loadErrorTitle")}
              line={t("web.goalPages.list.loadErrorLine")}
              action={{
                label: t("web.goalPages.list.loadAgain"),
                onClick: onRetry,
              }}
            />
          </div>
        ) : isEmpty ? (
          <div className={css.centeredState}>
            <PageListState
              title={t("web.goalPages.list.emptyTitle")}
              line={t("web.goalPages.list.emptyLine")}
              action={
                showCreate
                  ? {
                      label: t("web.goalPages.list.newGoal"),
                      onClick: () => {
                        onDialog({ kind: "create" });
                      },
                    }
                  : undefined
              }
            />
          </div>
        ) : onlyFinishedHidden ? (
          <div className={css.centeredState}>
            <PageListState
              pose="approved"
              title={t("web.goalPages.list.onlyFinishedTitle")}
              line={t("web.goalPages.list.onlyFinishedLine")}
              actionContent={
                <Button
                  variant="secondary"
                  size={phone ? "touch" : "lg"}
                  onClick={() => {
                    updateChoice({ facts: { finished: true } });
                  }}
                >
                  {t("web.goalPages.list.showThem")}
                </Button>
              }
            />
          </div>
        ) : isNoMatch ? (
          <div className={css.centeredState}>
            <PageListState
              pose="not-found"
              title={
                hasSearchQuery
                  ? t("web.goalPages.list.noMatchQueryTitle", {
                      query: query.trim(),
                    })
                  : t("web.goalPages.list.noMatchFilterTitle")
              }
              line={
                hasSearchQuery
                  ? t("web.goalPages.list.noMatchQueryLine")
                  : t("web.goalPages.list.noMatchFilterLine")
              }
              actionContent={
                <Button
                  variant="secondary"
                  size={phone ? "touch" : "lg"}
                  onClick={() => {
                    onAddress({
                      ...address,
                      query: hasSearchQuery ? "" : query,
                      filters: hasSearchQuery ? filters : {},
                      page: 0,
                    });
                  }}
                >
                  {hasSearchQuery
                    ? t("web.goalPages.list.clearSearch")
                    : t("web.goalPages.list.clearFilters")}
                </Button>
              }
            />
          </div>
        ) : timeline ? (
          <GoalsTimeline
            goals={sorted}
            today={resolvedToday}
            reference={dateReference}
            readerId={readerId}
            phone={phone}
            showOwner={Boolean(choice.facts.owner)}
            showLastChange={Boolean(choice.facts.lastChange)}
            compare={format.compare}
            hrefFor={(goal) => sceneRouteHref(webBase, scope, "goal", goal.key)}
            onOpenGoal={onOpenGoal}
            onShowList={() => {
              updateChoice({ view: "list" });
              onAddress({ ...address, mode: "list", page: 0 });
            }}
          />
        ) : (
          <NamedOrderMotion
            list={orderList}
            intent={orderIntent}
            order={effectiveSort}
            query={query}
            filters={address.filters}
            rowSelector="[data-row-id]"
          >
            {listBody}
          </NamedOrderMotion>
        )}
      </div>

      {dialog?.kind === "create" && create && !unavailable && (
        <GoalSetupView
          ownerId={readerId}
          {...create}
          phone={phone}
          released={navigation.released}
          owner={reader}
          onClose={() => {
            onDialog();
          }}
          onAction={onCreate}
        />
      )}
    </section>
  );
}
