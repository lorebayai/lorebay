"use client";

import { useLocale, useTranslations } from "#translator";
import { CheckPipsTrack } from "@lorebay/ui/check-pips";
import { Dock } from "@lorebay/ui/dock";
import { FactList, FactMeter, type Fact } from "@lorebay/ui/fact-list";
import { Link } from "@lorebay/ui/link";
import { Icon } from "@lorebay/ui/icon";
import { IconButton } from "@lorebay/ui/icon-button";
import { Menu, MenuContent, MenuItem, MenuTrigger } from "@lorebay/ui/menu";
import { PhoneSheetAction } from "@lorebay/ui/phone-sheet";
import {
  PinIconButton,
  PinMoreSheet,
  type RecordPinControls,
  readerPin,
} from "@lorebay/ui/pin-button";
import { StatusLine, type StatusLineProps } from "@lorebay/ui/status-line";
import {
  Tabs,
  TabsIndicator,
  TabsList,
  TabsPanel,
  TabsTab,
} from "@lorebay/ui/tabs";
import {
  WaitingCard,
  type DecisionReceipt,
  type WaitingAction,
} from "@lorebay/ui/waiting-card";
import {
  ChevronLeft,
  ChevronRight,
  Copy,
  Ellipsis,
  MessageSquare,
} from "lucide-react";
import { useContext, type ReactNode } from "react";
import { FrameWebBase } from "../../../../shell/app-frame";
import {
  allowedRouteHref,
  allowedSourceHref,
  followRouteLink,
  sceneRouteHref,
  sceneScopeKey,
  type SceneNavigation,
} from "../../../../shell/route-navigation";
import { AddressStateView } from "../../../../shell/not-found/address-state-view";
import { isReleased } from "../../../../capabilities";
import {
  ChecksTab,
  CheckSubView,
  openedCheck,
  useCheckRowFocus,
  type ChecksTabProps,
} from "./checks-tab";
import { DetailsTab, type DetailsTabProps } from "./details-tab";
import { elapsedDays, type GoalDialog, type GoalTab } from "./goal-model";
import { formatSpendAmount } from "@lorebay/ui/spend-figure";
import { UpdatesTab, type UpdatesTabProps } from "./updates-tab";
import { WorkTab, type WorkTabProps } from "./work-tab";
import css from "./goal-page-view.module.css";
import { LtrValue } from "@lorebay/ui/ltr-value";
import { formats, useFormats, type Formats } from "@lorebay/ui/format";
import type { Translate } from "@lorebay/ui/messages";

type HeldGoalDecision = { requestId: string; version: number };

export interface GoalPageViewProps extends SceneNavigation {
  goalKey: string;
  goalId: string;
  record: { id: string; key: string; spaceId: string };
  phone: boolean;
  now: number;
  title: string;
  status: StatusLineProps;
  due?: { date: string; started: string };
  deadlineFact?: Fact;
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
    id?: "copy_link" | "copy_done_condition" | "open_live_view";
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
  checkTabLabel?: string;
  checks: Omit<ChecksTabProps, "onCheck" | "phone">;
  updates: UpdatesTabProps;
  work: Omit<WorkTabProps, "mapHref">;
  details: DetailsTabProps;
  onNavigate?: (href: string) => void;
}

const tabKeys = {
  checks: "web.goalPages.page.tabChecks",
  updates: "web.goalPages.page.tabUpdates",
  work: "web.goalPages.page.tabWork",
  details: "web.goalPages.page.tabDetails",
} as const;
const tabs = ["checks", "updates", "work", "details"] as const;

function goalFacts(
  t: Translate,
  format: Formats,
  locale: string,
  props: GoalPageViewProps,
): Fact[] {
  const { checks, due, now, spend, working } = props;
  const states = checks.checks.map(({ state }) =>
    state === "claimed" ? "says" : state,
  );
  const passed = states.filter((state) => state === "passed").length;
  const left = due && elapsedDays(now, due.date);
  const facts: Fact[] = [];
  if (props.deadlineFact) facts.push(props.deadlineFact);
  else if (due && left !== undefined)
    facts.push({
      label: t("web.goalPages.page.factDue"),
      value: format.monthDay(due.date),
      detail:
        left > 0
          ? t("web.goalPages.page.daysLeft", { days: left })
          : left === 0
            ? t("web.goalPages.page.dueToday")
            : t("web.goalPages.page.daysOverdue", { days: -left }),
      figure: (
        <FactMeter
          share={Math.max(
            0,
            Math.min(
              1,
              elapsedDays(due.started, now) /
                Math.max(1, elapsedDays(due.started, due.date)),
            ),
          )}
        />
      ),
    });
  facts.push({
    label: t("web.goalPages.page.factChecks"),
    value: t("web.goalPages.page.checksValue", {
      passed,
      total: states.length,
    }),
    figure: (
      <CheckPipsTrack states={states} variant="compact" aria-hidden="true" />
    ),
  });
  if (spend) {
    const spendOpts = { maximumFractionDigits: 2, minimumFractionDigits: 0 };
    const valueAmount = spend.used ?? spend.limit;
    if (valueAmount !== undefined) {
      const limit = spend.limit;
      facts.push({
        label:
          spend.used === undefined
            ? t("web.goalPages.page.factBudget")
            : t("web.goalPages.page.factSpent"),
        value: formatSpendAmount(
          t,
          format,
          valueAmount,
          spend.currency,
          spendOpts,
        ),
        detail:
          spend.used === undefined || limit === undefined
            ? undefined
            : t("web.goalPages.page.ofLimit", {
                limit: formatSpendAmount(
                  t,
                  format,
                  limit,
                  spend.currency,
                  spendOpts,
                ),
              }),
        figure:
          limit !== undefined ? (
            <FactMeter
              share={
                limit > 0
                  ? Math.min(1, (spend.used ?? 0) / limit)
                  : Number((spend.used ?? 0) > 0)
              }
            />
          ) : undefined,
      });
    }
  }
  if (working) {
    const { liveHref, ...fact } = working;
    facts.push({
      ...fact,
      desktopOnly: true,
      value: liveHref ? (
        <Link
          variant="ink"
          href={liveHref}
          title={t("web.goalPages.page.openLiveView")}
        >
          {fact.value}
        </Link>
      ) : (
        fact.value
      ),
    });
  }
  return facts;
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
      lanes: input.work.lanes.map((lane) => ({
        ...lane,
        liveHref: link(lane.liveHref),
        tasks: lane.tasks.map((item) => ({ ...item, href: link(item.href) })),
      })),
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
    dialog,
    onDialog,
    checks,
    updates,
    work,
    details,
    onNavigate,
  } = props;
  const opened =
    tab === "checks"
      ? openedCheck(
          checks.checks,
          checks.openCheck,
          phone && !checks.evidenceHref,
        )
      : undefined;
  const article = useCheckRowFocus(opened?.id);
  const checkThis =
    canWrite && canCheck
      ? (checkId: string) => {
          onDialog({ kind: "check", checkId });
        }
      : undefined;
  const pin = props.pin;
  const pinMore = phone ? pin : undefined;
  const moreTrigger = (
    <IconButton
      icon={Ellipsis}
      label={t("web.goalPages.page.goalActions")}
      size="md"
      data-goal-actions=""
    />
  );
  const copyLink = menu?.find(({ id }) => id === "copy_link");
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
  const remaining = checks.checks.filter(
    ({ state }) => state !== "passed",
  ).length;
  const panels = {
    checks: <ChecksTab {...checks} phone={phone} onCheck={checkThis} />,
    updates: <UpdatesTab {...updates} />,
    work: <WorkTab {...work} />,
    details: <DetailsTab {...details} />,
  };
  return (
    <article
      ref={article}
      className={css.page}
      data-page-column="wide"
      data-phone={phone || undefined}
      onClick={(event) => {
        if (!(event.target instanceof Element)) return;
        const anchor = event.target.closest("a");
        if (anchor?.target || anchor?.hasAttribute("download")) return;
        const href = link(anchor?.getAttribute("href") ?? undefined);
        if (href) followRouteLink(event, href, onNavigate);
      }}
    >
      <div className={css.layout} hidden={Boolean(opened)}>
        <header className={css.header}>
          <div className={css.titleRow}>
            {(onComments || Boolean(menu?.length) || Boolean(pin)) && (
              <div className={css.tools}>
                {onComments && (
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
                    {!!commentCount && (
                      <span>{format.number(commentCount)}</span>
                    )}
                  </IconButton>
                )}
                {!phone && pin && <PinIconButton {...pin} />}
                {pinMore ? (
                  <PinMoreSheet
                    {...pinMore}
                    trigger={moreTrigger}
                    actions={
                      menu?.length ? (
                        <>
                          {copyLink && (
                            <PhoneSheetAction
                              icon={Copy}
                              onClick={copyLink.run}
                            >
                              {copyLink.label}
                            </PhoneSheetAction>
                          )}
                          {menu.map((item) =>
                            item === copyLink ? null : (
                              <PhoneSheetAction
                                key={item.id ?? item.label}
                                onClick={item.run}
                              >
                                {item.label}
                              </PhoneSheetAction>
                            ),
                          )}
                        </>
                      ) : null
                    }
                  />
                ) : (
                  !!menu?.length && (
                    <Menu presentation="popover">
                      <MenuTrigger render={moreTrigger} />
                      <MenuContent>
                        {menu.map(({ id, label, run }) => (
                          <MenuItem key={id ?? label} onClick={run}>
                            {label}
                          </MenuItem>
                        ))}
                      </MenuContent>
                    </Menu>
                  )
                )}
              </div>
            )}
            <h1>{title}</h1>
          </div>
          {spaceBanner}
          <StatusLine {...status} />
          {availability}
        </header>
        <aside
          className={css.side}
          aria-label={t("web.goalPages.page.factsAndDecisions")}
        >
          {!phone && (
            <WaitingCard action={waiting} receipt={receipt} pager={pager} />
          )}
          <FactList
            facts={goalFacts(t, dueFormat, locale, props)}
            phone={phone}
          />
        </aside>
        <div className={css.main}>
          <Tabs
            value={tab}
            onValueChange={(value) => {
              const next = tabs.find((id) => id === value);
              if (next) onTab(next);
            }}
          >
            <TabsList
              className={css.tabs}
              aria-label={t("web.goalPages.page.goalViews")}
            >
              {tabs.map((id) => (
                <TabsTab
                  key={id}
                  value={id}
                  className={phone ? css.phoneTab : undefined}
                >
                  {id === "checks"
                    ? (props.checkTabLabel ?? t(tabKeys.checks))
                    : t(tabKeys[id])}
                  {id === "checks" && !props.checkTabLabel && remaining > 0 && (
                    <span className={css.count}>
                      {format.number(remaining)}
                    </span>
                  )}
                </TabsTab>
              ))}
              <TabsIndicator />
            </TabsList>
            {tabs.map((id) => (
              <TabsPanel className={css.panel} key={id} value={id}>
                {panels[id]}
              </TabsPanel>
            ))}
          </Tabs>
        </div>
      </div>
      {opened && (
        <CheckSubView
          key={opened.id}
          check={opened}
          headingLevel={1}
          onBack={() => {
            checks.onOpenCheck(undefined);
          }}
          onCheck={checkThis}
        />
      )}
      {phone && !opened && (
        <Dock
          className={css.phoneDock}
          action={waiting}
          receipt={receipt}
          pager={pager}
          count={count}
          modalOpen={Boolean(dialog)}
        />
      )}
    </article>
  );
}
