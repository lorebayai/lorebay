"use client";

import { useLocale, useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import { CheckPipsBar, type CheckPipState } from "@lorebay/ui/check-pips";
import {
  Disclosure,
  DisclosurePanel,
  DisclosureTrigger,
} from "@lorebay/ui/disclosure";
import { DrawerClose } from "@lorebay/ui/drawer";
import type { Fact } from "@lorebay/ui/fact-list";
import { formats, useFormats } from "@lorebay/ui/format";
import { Icon } from "@lorebay/ui/icon";
import { IconButton } from "@lorebay/ui/icon-button";
import { Link } from "@lorebay/ui/link";
import { LtrValue } from "@lorebay/ui/ltr-value";
import { Menu, MenuContent, MenuItem, MenuTrigger } from "@lorebay/ui/menu";
import {
  PhoneSheet,
  PhoneSheetAction,
  PhoneSheetContent,
} from "@lorebay/ui/phone-sheet";
import {
  PinIconButton,
  PinMoreSheet,
  readerPin,
  type RecordPinControls,
} from "@lorebay/ui/pin-button";
import { formatSpendAmount } from "@lorebay/ui/spend-figure";
import { StateChip, type StateChipTone } from "@lorebay/ui/state-chip";
import type { StatusLineProps } from "@lorebay/ui/status-line";
import type { DecisionReceipt, WaitingAction } from "@lorebay/ui/waiting-card";
import {
  ArrowLeft,
  ChevronDown,
  ChevronLeft,
  ChevronRight,
  Ellipsis,
  MessageSquare,
} from "lucide-react";
import { useContext, useState, type ReactNode } from "react";
import { isReleased } from "../../../../capabilities";
import { FrameWebBase } from "../../../../shell/app-frame";
import { AddressStateView } from "../../../../shell/not-found/address-state-view";
import {
  allowedRouteHref,
  allowedSourceHref,
  followRouteLink,
  sceneRouteHref,
  sceneScopeKey,
  type SceneNavigation,
} from "../../../../shell/route-navigation";
import {
  ChecksTab,
  CheckSubView,
  openedCheck,
  useCheckRowFocus,
  type ChecksTabProps,
} from "./checks-tab";
import {
  DetailsTab,
  GoalPeriodsList,
  GoalSpend,
  type DetailsTabProps,
} from "./details-tab";
import { GoalFold } from "./goal-fold";
import type { GoalDialog, GoalTab, StandingPeriod } from "./goal-model";
import { GoalPeriods } from "./goal-periods";
import { GoalProgressRing } from "./goal-progress-ring";
import { UpdatesTab, type UpdatesTabProps } from "./updates-tab";
import { WorkTab, type WorkTabProps } from "./work-tab";
import css from "./goal-page-view.module.css";

type HeldGoalDecision = { requestId: string; version: number };

export interface GoalReadyInfo {
  agent?: string;
  checkedCount: number;
  claimCount: number;
  totalCount: number;
}

export interface GoalPageViewProps extends SceneNavigation {
  goalKey: string;
  goalId: string;
  record: { id: string; key: string; spaceId: string };
  phone: boolean;
  now: number;
  title: string;
  spaceName?: string;
  backHref?: string;
  dateLabel?: string;
  /** The day an open period's successor starts, as shown. */
  repeatsOn?: string;
  periods?: readonly StandingPeriod[];
  periodUnit?: string;
  tasksCount?: number;
  readyInfo?: GoalReadyInfo;
  liveSpendLines?: readonly string[];
  status: StatusLineProps;
  due?: { date: string; started: string };
  spend?: { used?: number; limit?: number; currency?: string };
  working?: Omit<Fact, "desktopOnly"> & { liveHref?: string };
  waiting?: WaitingAction & { spaceId: string; goalId: string };
  waitingPosition?: {
    index: number;
    size: number;
    onMove: (direction: -1 | 1) => void;
  };
  receipt?: DecisionReceipt & {
    goalId: string;
    spaceId: string;
    held?: HeldGoalDecision;
  };
  heldDecision?: HeldGoalDecision & { goalId: string; spaceId: string };
  commentCount?: number;
  onComments?: () => void;
  menu?: readonly {
    id?:
      | "copy_link"
      | "copy_done_condition"
      | "open_live_view"
      | "edit"
      | "drop"
      | "reopen"
      | "history"
      | "make_repeat";
    label: string;
    run: () => void;
  }[];
  pin?: RecordPinControls;
  availability?: ReactNode;
  spaceBanner?: ReactNode;
  tab: GoalTab;
  onTab: (tab: GoalTab) => void;
  dialog?: GoalDialog;
  onDialog: (dialog?: GoalDialog) => void;
  checks: Omit<ChecksTabProps, "onCheck" | "phone">;
  updates: UpdatesTabProps;
  work: Omit<WorkTabProps, "mapHref">;
  details: DetailsTabProps;
  onNavigate?: (href: string) => void;
}

function toChipTone(tone: StatusLineProps["tone"]): StateChipTone {
  if (tone === "on") return "on";
  if (tone === "off") return "off";
  if (tone === "risk") return "risk";
  return "neutral";
}

function toPipState(
  state: ChecksTabProps["checks"][number]["state"],
): CheckPipState {
  return state === "claimed" ? "says" : state;
}

export function GoalPageView(input: GoalPageViewProps) {
  const frameBase = useContext(FrameWebBase);
  const base = input.webBase ?? frameBase;
  const { spaceId, goalId, goalKey, record } = input;
  if (
    !goalId ||
    record.id !== goalId ||
    record.key !== goalKey ||
    record.spaceId !== spaceId ||
    !sceneRouteHref(base, input, "goal", goalKey)
  )
    return <AddressStateView state="no-access" phone={input.phone} />;
  return (
    <GoalPage key={sceneScopeKey(input, goalId)} {...input} webBase={base} />
  );
}

function GoalPage(input: GoalPageViewProps) {
  const t = useTranslations();
  const locale = useLocale();
  const format = useFormats();
  const dueFormat = formats(locale, "UTC");
  const { navigation, spaceId, goalKey, webBase = "" } = input;
  const canWrite =
    navigation.permissions?.has("write_content") && !input.availability;
  const canCheck = isReleased("goal_check_forms", navigation.released);
  const comments = isReleased("comments", navigation.released);
  const tasksHref = sceneRouteHref(webBase, input, "tasks");
  const builtGoalsHref = sceneRouteHref(webBase, input, "goals");
  const backHref =
    input.backHref && builtGoalsHref ? builtGoalsHref : undefined;
  const spaceHref = sceneRouteHref(webBase, input, "space");
  const phoneBackHref = builtGoalsHref ?? spaceHref;
  const scopedWaiting =
    input.waiting?.spaceId === spaceId &&
    input.waiting.goalId === input.goalId &&
    canWrite
      ? input.waiting
      : undefined;
  const link = (href?: string) =>
    allowedRouteHref(webBase, navigation, href, undefined, { spaceId });
  const source = (href?: string) =>
    allowedSourceHref(webBase, navigation, href, undefined, { spaceId });
  const { evidenceHref } = input.checks;
  const { receipt: incomingReceipt, heldDecision } = input;
  const scopedReceipt =
    incomingReceipt?.spaceId === spaceId &&
    incomingReceipt.goalId === input.goalId
      ? {
          ...incomingReceipt,
          onUndo:
            canWrite &&
            incomingReceipt.held &&
            heldDecision?.goalId === input.goalId &&
            heldDecision.spaceId === spaceId &&
            incomingReceipt.held.requestId === heldDecision.requestId &&
            incomingReceipt.held.version === heldDecision.version
              ? incomingReceipt.onUndo
              : undefined,
        }
      : undefined;

  const props: GoalPageViewProps & { work: WorkTabProps } = {
    ...input,
    waiting: scopedWaiting,
    waitingPosition: scopedWaiting ? input.waitingPosition : undefined,
    receipt: scopedReceipt,
    menu: input.menu?.filter(
      ({ id }) =>
        id === "copy_link" ||
        (id === "open_live_view"
          ? isReleased("live_view", navigation.released)
          : id === "copy_done_condition"
            ? isReleased("copy_done_condition", navigation.released)
            : id === "history"
              ? Boolean(sceneRouteHref(webBase, input, "goal_history", goalKey))
              : canWrite),
    ),
    pin: readerPin(
      isReleased("pins", navigation.released) ? input.pin : undefined,
      Boolean(canWrite),
    ),
    onComments: comments ? input.onComments : undefined,
    commentCount: comments ? input.commentCount : undefined,
    working: input.working && {
      ...input.working,
      liveHref: allowedRouteHref(
        webBase,
        navigation,
        input.working.liveHref,
        "goal_live",
        { spaceId, params: { key: goalKey } },
      ),
    },
    checks: {
      ...input.checks,
      checks: input.checks.checks.map((check) => {
        const href = source(check.proof?.href);
        return {
          ...check,
          proof: check.proof && href ? { ...check.proof, href } : undefined,
          proofLinks: check.proofLinks
            ?.map((item) => {
              const allowed = source(item.href);
              return allowed ? { ...item, href: allowed } : undefined;
            })
            .filter(
              (item): item is { href: string; label: string } =>
                item !== undefined,
            ),
          proofWords: href
            ? check.proofWords
            : (check.proof?.label ?? check.proofWords),
        };
      }),
      evidenceHref: evidenceHref && ((check) => source(evidenceHref(check))),
    },
    work: {
      ...input.work,
      mapHref: tasksHref
        ? `${tasksHref}?goal=${encodeURIComponent(goalKey)}`
        : undefined,
      lanes: [],
      finished: input.work.finished?.map((item) => ({
        ...item,
        href: link(item.href),
      })),
      results: input.work.results?.map((item) => ({
        ...item,
        href: link(item.href),
      })),
      questions: input.work.questions?.map((item) => ({
        ...item,
        href: link(item.href),
      })),
    },
    details: {
      ...input.details,
      addGate: canWrite ? input.details.addGate : undefined,
      onStop: canWrite ? input.details.onStop : undefined,
    },
    dialog:
      canWrite && (input.dialog?.kind !== "check" || canCheck)
        ? input.dialog
        : undefined,
    onDialog: (dialog) => {
      if (!dialog || (canWrite && (dialog.kind !== "check" || canCheck)))
        input.onDialog(dialog);
    },
    onNavigate: navigation.onNavigate ?? input.onNavigate,
  };

  const {
    phone,
    title,
    status,
    waiting,
    waitingPosition,
    receipt,
    commentCount,
    onComments,
    menu,
    availability,
    spaceBanner,
    tab,
    onTab,
    checks,
    updates,
    work,
    details,
    onNavigate,
    spaceName,
    due,
    spend,
    working,
    readyInfo,
    liveSpendLines,
  } = props;

  const periods = props.periods ?? details.periods;
  const pipStates = checks.checks.map(({ state }) => toPipState(state));
  const checkThis =
    canWrite && canCheck
      ? (checkId: string) => {
          props.onDialog({ kind: "check", checkId });
        }
      : undefined;

  const isProposal = Boolean(details.recorded) || waiting?.id === "proposal";
  const [prevTab, setPrevTab] = useState(tab);
  const [checksOpenPhone, setChecksOpenPhone] = useState(false);
  const [openedWaitingId, setOpenedWaitingId] = useState<string>();
  const [checksShownOnReady, setChecksShownOnReady] = useState(false);
  const [detailsSheetOpen, setDetailsSheetOpen] = useState(
    () =>
      phone &&
      !isProposal &&
      (tab === "work" || tab === "updates" || tab === "details"),
  );
  const [openFolds, setOpenFolds] = useState(() => ({
    tasks: tab === "work",
    activity: tab === "updates",
    budget: false,
    periods: false,
    details: tab === "details",
  }));
  if (prevTab !== tab) {
    setPrevTab(tab);
    if (tab === "work" || tab === "updates" || tab === "details") {
      setOpenFolds((current) => ({
        ...current,
        tasks: current.tasks || tab === "work",
        activity: current.activity || tab === "updates",
        details: current.details || tab === "details",
      }));
      if (phone && !isProposal) setDetailsSheetOpen(true);
    }
  }

  const opened = openedCheck(
    checks.checks,
    checks.openCheck,
    phone && !checks.evidenceHref,
  );
  const article = useCheckRowFocus(opened?.id);

  const count =
    waitingPosition && waitingPosition.size > 1
      ? t("web.goalPages.page.pagerCount", {
          index: waitingPosition.index + 1,
          size: waitingPosition.size,
        })
      : undefined;
  const pager = count && waitingPosition && (
    <span
      className={css.pager}
      aria-label={t("web.goalPages.page.waitingRequests")}
    >
      <IconButton
        icon={ChevronLeft}
        label={t("web.goalPages.page.previousRequest")}
        size={phone ? "md" : "sm"}
        onClick={() => {
          waitingPosition.onMove(-1);
        }}
      />
      <span aria-live="polite">
        <LtrValue>{count}</LtrValue>
      </span>
      <IconButton
        icon={ChevronRight}
        label={t("web.goalPages.page.nextRequest")}
        size={phone ? "md" : "sm"}
        onClick={() => {
          waitingPosition.onMove(1);
        }}
      />
    </span>
  );

  const spendOpts = { maximumFractionDigits: 2, minimumFractionDigits: 0 };
  const budgetAmount = details.spend?.budget ?? spend?.limit;
  const usedAmount = details.spend?.used ?? spend?.used;
  const spendCurrency = details.spend?.currency ?? spend?.currency;
  const budgetSummary =
    budgetAmount !== undefined
      ? usedAmount !== undefined
        ? t("web.goalPages.page.budgetOf", {
            used: formatSpendAmount(
              t,
              dueFormat,
              usedAmount,
              spendCurrency,
              spendOpts,
            ),
            limit: formatSpendAmount(
              t,
              dueFormat,
              budgetAmount,
              spendCurrency,
              spendOpts,
            ),
          })
        : formatSpendAmount(
            t,
            dueFormat,
            budgetAmount,
            spendCurrency,
            spendOpts,
          )
      : usedAmount !== undefined
        ? formatSpendAmount(t, dueFormat, usedAmount, spendCurrency, spendOpts)
        : undefined;
  const hasBudget = Boolean(
    details.spend || (liveSpendLines && liveSpendLines.length > 0),
  );
  const hasPeriods = Boolean(periods && periods.length > 0);
  const activityCount = updates.updates.length + (updates.current ? 1 : 0);
  const hasActivity = activityCount > 0;
  const hasWorkItems = Boolean(
    work.questions?.length ||
    work.results?.length ||
    work.finished?.length ||
    work.summary?.length,
  );
  const tasksCount =
    props.tasksCount ??
    (work.questions?.length ?? 0) +
      (work.results?.length ?? 0) +
      (work.finished?.length ?? 0);
  const tasksHrefScoped = work.mapHref;
  const showTasksFold = hasWorkItems || tasksCount > 0;

  const workingNode = working && (
    <div className={css.workingRow}>
      {working.figure}
      <span>
        {working.liveHref ? (
          <Link
            variant="ink"
            href={working.liveHref}
            title={t("web.goalPages.page.openLiveView")}
          >
            {working.value}
          </Link>
        ) : (
          working.value
        )}
        {working.detail ? <> · {working.detail}</> : null}
      </span>
    </div>
  );

  const openDetails = () => {
    setOpenFolds((current) => ({ ...current, details: true }));
    onTab("details");
    if (phone) {
      setDetailsSheetOpen(true);
      return;
    }
    requestAnimationFrame(() => {
      document
        .querySelector<HTMLElement>("[data-goal-details-fold]")
        ?.scrollIntoView({ block: "nearest" });
    });
  };

  const hasHistory =
    Boolean(details.history?.length) &&
    !menu?.some(({ id }) => id === "history");
  const pin = props.pin;
  const openHistory = () => {
    setOpenFolds((current) => ({ ...current, details: true }));
    onTab("details");
    if (phone) setDetailsSheetOpen(true);
    requestAnimationFrame(() => {
      document
        .querySelector<HTMLElement>("[data-goal-history]")
        ?.scrollIntoView({ block: "nearest" });
    });
  };
  const openDetailsSheet = () => {
    setOpenFolds((current) => ({ ...current, details: true }));
    setDetailsSheetOpen(true);
  };
  const moreTrigger = (
    <IconButton
      icon={Ellipsis}
      label={t("web.goalPages.page.goalActions")}
      size={phone ? "touch" : "md"}
      data-goal-actions=""
    />
  );
  const hasMenuHistory = Boolean(
    menu?.some(
      (item) =>
        item.id === "history" ||
        item.label === t("web.goalPages.page.historyMenu"),
    ),
  );
  const rawMenu = (menu ?? []).flatMap((item) => {
    if (item.id === "copy_link" && hasHistory && !hasMenuHistory) {
      return [
        {
          id: "history" as const,
          label: t("web.goalPages.page.historyMenu"),
          run: openHistory,
        },
        item,
      ];
    }
    return [item];
  });
  const withHistory =
    hasHistory && !hasMenuHistory && !menu?.some(({ id }) => id === "copy_link")
      ? [
          ...rawMenu,
          {
            id: "history" as const,
            label: t("web.goalPages.page.historyMenu"),
            run: openHistory,
          },
        ]
      : rawMenu;
  const menuItems = [
    ...withHistory.filter(({ id }) => id !== "drop"),
    ...withHistory.filter(({ id }) => id === "drop"),
  ];
  const tools = (onComments ||
    Boolean(menuItems.length) ||
    Boolean(pin) ||
    phone) && (
    <div className={css.tools}>
      {!phone && onComments && (
        <IconButton
          className={css.comments}
          icon={MessageSquare}
          size="md"
          data-count={commentCount || undefined}
          label={
            commentCount
              ? t("web.goalPages.page.openCommentCount", {
                  count: commentCount,
                })
              : t("web.goalPages.page.openComments")
          }
          onClick={onComments}
        >
          <Icon icon={MessageSquare} />
          {!!commentCount && <span>{format.number(commentCount)}</span>}
        </IconButton>
      )}
      {!phone && pin && <PinIconButton {...pin} />}
      {phone && pin ? (
        <PinMoreSheet
          {...pin}
          trigger={moreTrigger}
          actions={
            <>
              {onComments && (
                <PhoneSheetAction icon={MessageSquare} onClick={onComments}>
                  {commentCount
                    ? t("web.goalPages.page.openCommentCount", {
                        count: commentCount,
                      })
                    : t("web.goalPages.page.openComments")}
                </PhoneSheetAction>
              )}
              {menuItems
                .filter(({ id }) => id !== "drop")
                .map((item) => (
                  <PhoneSheetAction
                    key={item.id ?? item.label}
                    onClick={item.run}
                  >
                    {item.label}
                  </PhoneSheetAction>
                ))}
              <PhoneSheetAction onClick={openDetailsSheet}>
                {t("web.goalPages.page.seeDetails")}
              </PhoneSheetAction>
              {menuItems
                .filter(({ id }) => id === "drop")
                .map((item) => (
                  <PhoneSheetAction
                    key={item.id ?? item.label}
                    onClick={item.run}
                  >
                    {item.label}
                  </PhoneSheetAction>
                ))}
            </>
          }
        />
      ) : (
        (Boolean(menuItems.length) || phone) && (
          <Menu presentation={phone ? "sheet" : "popover"}>
            <MenuTrigger render={moreTrigger} />
            <MenuContent>
              {phone && onComments && (
                <MenuItem onClick={onComments}>
                  {commentCount
                    ? t("web.goalPages.page.openCommentCount", {
                        count: commentCount,
                      })
                    : t("web.goalPages.page.openComments")}
                </MenuItem>
              )}
              {menuItems
                .filter(({ id }) => id !== "drop")
                .map(({ id, label, run }) => (
                  <MenuItem key={id ?? label} onClick={run}>
                    {label}
                  </MenuItem>
                ))}
              {phone && (
                <MenuItem onClick={openDetailsSheet}>
                  {t("web.goalPages.page.seeDetails")}
                </MenuItem>
              )}
              {menuItems
                .filter(({ id }) => id === "drop")
                .map(({ id, label, run }) => (
                  <MenuItem key={id ?? label} onClick={run}>
                    {label}
                  </MenuItem>
                ))}
            </MenuContent>
          </Menu>
        )
      )}
    </div>
  );

  const dateText =
    props.dateLabel ??
    (due
      ? t("web.goalPages.page.dueDate", {
          date: dueFormat.monthDay(due.date),
        })
      : undefined);
  const periodUnit = props.periodUnit ?? "week";
  const recentPeriods = periods?.slice(-8) ?? [];
  const periodsHeld = recentPeriods.filter(
    ({ outcome }) => outcome === "held",
  ).length;
  const periodsTotal = recentPeriods.length;
  const readyLabel = readyInfo
    ? readyInfo.claimCount > 0 && readyInfo.checkedCount > 0 && readyInfo.agent
      ? t.rich("web.goalPages.page.readyChecksLine", {
          checked: readyInfo.checkedCount,
          claimed: readyInfo.claimCount,
          agent: readyInfo.agent,
          v: (chunks) => <bdi>{chunks}</bdi>,
        })
      : readyInfo.claimCount > 0 && readyInfo.agent
        ? t.rich("web.goalPages.page.readyChecksClaimedOnly", {
            claimed: readyInfo.claimCount,
            agent: readyInfo.agent,
            v: (chunks) => <bdi>{chunks}</bdi>,
          })
        : t("web.goalPages.page.readyChecksAllChecked", {
            checked: readyInfo.checkedCount,
          })
    : undefined;

  const earlierWeeksFold = hasPeriods && periods && (
    <GoalFold
      title={t("web.goalPages.page.earlierWeeksFold", { unit: periodUnit })}
      count={periods.length}
      open={openFolds.periods}
      onOpenChange={(open) => {
        setOpenFolds((current) => ({ ...current, periods: open }));
      }}
    >
      <GoalPeriodsList periods={periods} />
    </GoalFold>
  );
  const foldsContent = (
    <>
      {earlierWeeksFold}
      {showTasksFold &&
        (!hasWorkItems && tasksHrefScoped ? (
          <a className={css.foldLink} href={tasksHrefScoped}>
            <span className={css.foldLabel}>
              {t("web.goalPages.page.tasksFold")}
              {tasksCount > 0 && (
                <span className={css.foldCount}>
                  {" "}
                  {t("web.goalPages.page.foldCount", { count: tasksCount })}
                </span>
              )}
            </span>
            <Icon icon={ChevronRight} />
          </a>
        ) : (
          <GoalFold
            title={t("web.goalPages.page.tasksFold")}
            count={tasksCount > 0 ? tasksCount : undefined}
            open={openFolds.tasks}
            onOpenChange={(open) => {
              setOpenFolds((current) => ({ ...current, tasks: open }));
            }}
          >
            <WorkTab {...work} />
          </GoalFold>
        ))}
      {hasActivity && (
        <GoalFold
          title={t("web.goalPages.page.activityFold")}
          count={activityCount}
          open={openFolds.activity}
          onOpenChange={(open) => {
            setOpenFolds((current) => ({ ...current, activity: open }));
          }}
        >
          {workingNode}
          <UpdatesTab {...updates} />
        </GoalFold>
      )}
      {hasBudget && (
        <GoalFold
          title={t("web.goalPages.page.budgetFold")}
          count={budgetSummary}
          open={openFolds.budget}
          onOpenChange={(open) => {
            setOpenFolds((current) => ({ ...current, budget: open }));
          }}
        >
          {details.spend ? (
            <GoalSpend {...details.spend} onStop={details.onStop} />
          ) : (
            <ul className={css.spendLines}>
              {liveSpendLines?.map((line, index) => (
                <li key={index}>{line}</li>
              ))}
            </ul>
          )}
        </GoalFold>
      )}
      <div data-goal-details-fold="">
        <GoalFold
          title={t("web.goalPages.page.detailsFold")}
          open={openFolds.details}
          onOpenChange={(open) => {
            setOpenFolds((current) => ({ ...current, details: open }));
          }}
        >
          {!hasActivity && workingNode}
          <DetailsTab {...details} hideSpend hidePeriods showHeading={false} />
        </GoalFold>
      </div>
    </>
  );

  const showChecksInline = !readyInfo || !waiting || checksShownOnReady;
  const firstCheckable = checks.checks.find(
    (check) =>
      check.canCheck &&
      checkThis &&
      check.state !== "passed" &&
      check.state !== "frozen",
  );
  const receiptBlock = receipt && (
    <div className={css.receipt} role="status" data-decision-receipt="">
      <span>{receipt.text}</span>
      {receipt.onUndo && (
        <Button
          size={phone ? "touch" : "sm"}
          variant="ghost"
          onClick={receipt.onUndo}
        >
          {t("web.goalPages.page.undoAction")}
        </Button>
      )}
    </div>
  );

  const waitingOpenPhone = Boolean(waiting && openedWaitingId === waiting.id);
  const isDirectPhoneWait = Boolean(
    waiting &&
    (readyInfo || waiting.id === "proposal" || checks.checks.length === 0),
  );
  const showPhoneWaiting = Boolean(
    waiting && (isDirectPhoneWait || waitingOpenPhone),
  );
  const phoneNoDock = showPhoneWaiting;
  const isWarningTone = status.tone === "off" || status.tone === "risk";
  const showStatusReason = Boolean(
    status.reason && (!readyInfo || isWarningTone),
  );
  const showPhoneWaitingWarning = Boolean(
    (isWarningTone && status.reason) || status.additional,
  );
  const phoneDateText = dateText?.replace(/^(Due|Every) /u, (match) =>
    match.toLowerCase(),
  );
  const phoneStatus = !props.repeatsOn ? (
    <>
      {status.word}
      {phoneDateText ? `, ${phoneDateText}` : ""}
    </>
  ) : hasPeriods ? (
    t.rich("web.goalPages.page.statusAgain", {
      status: () => status.word,
      date: props.repeatsOn,
    })
  ) : (
    t.rich("web.goalPages.page.statusRepeats", {
      status: () => status.word,
      code: periodUnit,
      date: props.repeatsOn,
    })
  );
  const statusAdditionalBlock = status.additional && (
    <div className={css.additionalReasons}>
      <Disclosure>
        <DisclosureTrigger variant="inline">
          {status.additionalLabel ??
            t("web.goalPages.page.moreReasons", { count: 1 })}
        </DisclosureTrigger>
        <DisclosurePanel>{status.additional}</DisclosurePanel>
      </Disclosure>
    </div>
  );
  const waitingBody = waiting && (
    <>
      <div className={css.waitingHead}>
        <div className={css.waitingIdentity}>
          {waiting.actor}
          <div className={css.waitingActorText}>
            <strong>{waiting.lead ?? waiting.heading}</strong>
            {(spaceName || waiting.subtitle) && (
              <span>
                {spaceName}
                {spaceName && waiting.subtitle ? " · " : null}
                {waiting.subtitle}
              </span>
            )}
          </div>
        </div>
        {pager}
      </div>
      <h2 className={css.waitingTitle} data-waiting-title="" tabIndex={-1}>
        {waiting.title}
      </h2>
      {readyInfo && (
        <div className={css.waitingFigureWell}>
          <span className={css.waitingFigureCount}>
            {t("web.goalPages.page.checksRatio", {
              passed: readyInfo.totalCount,
              total: readyInfo.totalCount,
            })}
          </span>
          <CheckPipsBar states={pipStates} />
        </div>
      )}
      {waiting.figure && !readyInfo && (
        <div className={css.waitingFigure}>{waiting.figure}</div>
      )}
      {waiting.detail && !readyInfo && (
        <div className={css.waitingDetail}>{waiting.detail}</div>
      )}
    </>
  );

  return (
    <article
      ref={article}
      className={css.page}
      data-page-column="task"
      data-phone={phone || undefined}
      data-phone-no-dock={phoneNoDock || undefined}
      onClick={(event) => {
        if (!(event.target instanceof Element)) return;
        const anchor = event.target.closest("a");
        if (anchor?.target || anchor?.hasAttribute("download")) return;
        const href = link(anchor?.getAttribute("href") ?? undefined);
        // The check-file redirect needs document navigation to bypass the Files drawer.
        if (
          allowedRouteHref(webBase, navigation, href, "goal_check_file", {
            spaceId,
          })
        )
          return;
        if (href) followRouteLink(event, href, onNavigate);
      }}
    >
      {phone ? (
        <>
          {!opened && (
            <div className={css.phoneHeaderRow} data-phone-header="">
              {checksOpenPhone || (showPhoneWaiting && !isDirectPhoneWait) ? (
                <button
                  type="button"
                  className={css.phoneBack}
                  aria-label={t("web.goalPages.page.backLabel")}
                  onClick={() => {
                    if (checksOpenPhone) setChecksOpenPhone(false);
                    else setOpenedWaitingId(undefined);
                  }}
                >
                  <Icon icon={ArrowLeft} />
                </button>
              ) : phoneBackHref ? (
                <a
                  className={css.phoneBack}
                  href={phoneBackHref}
                  aria-label={t("web.goalPages.page.backLabel")}
                >
                  <Icon icon={ArrowLeft} />
                </a>
              ) : (
                <span className={css.phoneBack} aria-hidden="true" />
              )}
              <h1
                className={css.phoneHeaderTitle}
                data-phone-title=""
                data-long={title.length > 40 || undefined}
              >
                {checksOpenPhone ? t("web.goalPages.page.checksTitle") : title}
              </h1>
              <span className={css.phoneHeaderActions}>{tools}</span>
            </div>
          )}
          {!opened && (spaceBanner || availability) && (
            <div className={css.phoneBanners}>
              {spaceBanner}
              {availability}
            </div>
          )}
          {opened ? (
            <CheckSubView
              showTargetReadings={canCheck}
              key={opened.id}
              check={opened}
              headingLevel={1}
              onBack={() => {
                checks.onOpenCheck(undefined);
              }}
              onCheck={checkThis}
            />
          ) : checksOpenPhone ? (
            <div className={css.phoneChecksBody}>
              <ChecksTab
                {...checks}
                phone
                inlineMode
                showTargetReadings={canCheck}
                onCheck={checkThis}
              />
            </div>
          ) : showPhoneWaiting && waiting ? (
            <div className={css.phoneScreen}>
              <div className={css.phoneAsk}>
                {showPhoneWaitingWarning && (
                  <div className={css.phoneWarning}>
                    {isWarningTone && status.reason && (
                      <p data-tone={status.tone === "off" ? "off" : undefined}>
                        <StateChip tone={toChipTone(status.tone)}>
                          {status.word}
                        </StateChip>{" "}
                        {status.reason}
                      </p>
                    )}
                    {statusAdditionalBlock}
                  </div>
                )}
                {waitingBody}
                {waiting.hint && (
                  <p className={css.waitingHint}>{waiting.hint}</p>
                )}
                {receiptBlock}
                {title.length > 40 && (
                  <h2 className={css.wholeName}>{title}</h2>
                )}
              </div>
              <div className={css.phoneFoot}>
                {readyLabel ? (
                  <button
                    type="button"
                    className={css.phoneChecksToggle}
                    onClick={() => {
                      setChecksOpenPhone(true);
                    }}
                  >
                    <span>{readyLabel}</span>
                    <Icon icon={ChevronRight} />
                  </button>
                ) : (
                  checks.checks.length > 0 && (
                    <button
                      type="button"
                      className={css.phoneChecksToggle}
                      onClick={() => {
                        setChecksOpenPhone(true);
                      }}
                    >
                      <span>{t("web.goalPages.page.seeTheChecks")}</span>
                      <Icon icon={ChevronRight} />
                    </button>
                  )
                )}
                <div className={css.waitingActions}>{waiting.actions}</div>
                <button
                  type="button"
                  className={css.phoneSeeDetails}
                  onClick={openDetailsSheet}
                >
                  {t("web.goalPages.page.seeDetails")}
                </button>
              </div>
            </div>
          ) : (
            <div className={css.phoneScreen}>
              <div className={css.phoneCenter}>
                {hasPeriods && periods ? (
                  <>
                    <GoalPeriods periods={periods} phone />
                    <h2>
                      {t("web.goalPages.page.periodsPhoneSummary", {
                        unit: periodUnit,
                        held: periodsHeld,
                        total: periodsTotal,
                      })}
                    </h2>
                    <p data-tone={status.tone === "off" ? "off" : undefined}>
                      {phoneStatus}
                    </p>
                    {isWarningTone && status.reason && <p>{status.reason}</p>}
                    {statusAdditionalBlock}
                    {title.length > 40 && (
                      <h2 className={css.wholeName} data-long="">
                        {title}
                      </h2>
                    )}
                  </>
                ) : (
                  <>
                    <GoalProgressRing states={pipStates} />
                    <h2 data-long={title.length > 40 || undefined}>
                      {title.length > 40 ? title : phoneStatus}
                    </h2>
                    {title.length > 40 && (
                      <p data-tone={status.tone === "off" ? "off" : undefined}>
                        {phoneStatus}
                      </p>
                    )}
                    {status.reason && (
                      <p
                        data-tone={
                          title.length <= 40 && status.tone === "off"
                            ? "off"
                            : undefined
                        }
                      >
                        {status.reason}
                      </p>
                    )}
                    {statusAdditionalBlock}
                  </>
                )}
                {receiptBlock}
              </div>
              <div className={css.phoneFoot}>
                {waiting ? (
                  <Button
                    variant="primary"
                    size="touch"
                    onClick={() => {
                      if (waiting.openDirect) waiting.openDirect();
                      else setOpenedWaitingId(waiting.id);
                    }}
                  >
                    {waiting.openLabel}
                  </Button>
                ) : (
                  firstCheckable &&
                  checkThis && (
                    <Button
                      variant="primary"
                      size="touch"
                      onClick={() => {
                        checkThis(firstCheckable.id);
                      }}
                    >
                      {t("web.goalPages.page.checkAction")}
                    </Button>
                  )
                )}
                <Button
                  size="touch"
                  onClick={() => {
                    setChecksOpenPhone(true);
                  }}
                >
                  {t("web.goalPages.page.seeTheChecks")}
                </Button>
              </div>
            </div>
          )}
          <PhoneSheet
            open={detailsSheetOpen}
            onOpenChange={setDetailsSheetOpen}
          >
            <PhoneSheetContent
              title={t("web.goalPages.page.detailsFold")}
              titleAction={
                <DrawerClose
                  className={css.sheetDone}
                  render={<Button variant="ghost" size="sm" />}
                >
                  {t("web.goalPages.page.doneAction")}
                </DrawerClose>
              }
            >
              <div className={css.phoneSheetFolds}>{foldsContent}</div>
            </PhoneSheetContent>
          </PhoneSheet>
        </>
      ) : (
        <div className={css.layout}>
          {backHref && (
            <a className={css.backLink} href={backHref}>
              <Icon icon={ChevronLeft} />
              {t("web.goalPages.page.backToGoals")}
            </a>
          )}
          <header className={css.header}>
            <div className={css.titleRow}>
              {tools}
              <h1>{title}</h1>
            </div>
            <div className={css.statusRow}>
              <StateChip tone={toChipTone(status.tone)}>
                {status.word}
              </StateChip>
              {dateText && <span>{dateText}</span>}
            </div>
            {spaceBanner}
            {availability}
            {showStatusReason && (
              <p className={css.statusReason}>{status.reason}</p>
            )}
            {statusAdditionalBlock}
          </header>
          <div className={css.bodyGrid}>
            <div className={css.main}>
              {waiting && (
                <section
                  className={css.waitingCard}
                  aria-label={waiting.heading}
                  data-waiting-card=""
                >
                  {waitingBody}
                  {readyLabel && (
                    <div className={css.waitingMetaLine}>
                      <button
                        type="button"
                        className={css.quietToggle}
                        aria-expanded={checksShownOnReady}
                        onClick={() => {
                          setChecksShownOnReady((current) => !current);
                        }}
                      >
                        <span>{readyLabel}</span>
                        <Icon icon={ChevronDown} />
                      </button>
                      <button
                        type="button"
                        className={css.quietToggle}
                        onClick={openDetails}
                      >
                        <span>{t("web.goalPages.page.seeDetails")}</span>
                        <Icon icon={ChevronDown} />
                      </button>
                    </div>
                  )}
                  <div className={css.waitingActions}>{waiting.actions}</div>
                  {waiting.hint && (
                    <p className={css.waitingHint}>{waiting.hint}</p>
                  )}
                </section>
              )}
              {receiptBlock}
              {hasPeriods && periods && (
                <>
                  <p className={css.statusReason}>
                    {t("web.goalPages.page.periodsGoodSummary", {
                      unit: periodUnit,
                      held: periodsHeld,
                      total: periodsTotal,
                    })}
                  </p>
                  <GoalPeriods periods={periods} phone={false} />
                </>
              )}
              {showChecksInline && (
                <>
                  {!hasPeriods && !readyInfo && pipStates.length > 0 && (
                    <div className={css.checksBar}>
                      <CheckPipsBar states={pipStates} />
                    </div>
                  )}
                  <ChecksTab
                    {...checks}
                    phone={false}
                    onCheck={checkThis}
                    inlineMode
                    showTargetReadings={canCheck}
                  />
                </>
              )}
            </div>
            <aside
              className={css.folds}
              aria-label={t("web.goalPages.page.detailsFold")}
            >
              {foldsContent}
            </aside>
          </div>
        </div>
      )}
    </article>
  );
}
