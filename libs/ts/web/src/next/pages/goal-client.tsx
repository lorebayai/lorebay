"use client";

import { OutcomeLine } from "@lorebay/ui/outcome-line";

import { useTranslations } from "#translator";
import { AgentMark } from "@lorebay/ui/agent-mark";
import { Button } from "@lorebay/ui/button";
import { formats } from "@lorebay/ui/format";
import { Link } from "@lorebay/ui/link";
import { ManualCopy } from "@lorebay/ui/manual-copy";
import { Notice } from "@lorebay/ui/notice";
import type { WaitingAction } from "@lorebay/ui/waiting-card";
import { useRouter } from "next/navigation";
import { useRef, useState } from "react";
import type { GoalHistory, GoalRead } from "../../api/goals";
import { isReleased } from "../../capabilities";
import { newIdempotencyKey, refusalText } from "../../shell/action-result";
import { copyText } from "../../shell/copy-text";
import { useAppRefresh } from "../../shell/navigation";
import {
  basedRouteHref,
  connectToolAddress,
  sceneRouteHref,
  type SceneNavigation,
} from "../../shell/route-navigation";
import type { GoalTab } from "../../views/spaces/goals/goal-page/goal-model";
import { GoalPageView } from "../../views/spaces/goals/goal-page/goal-page-view";
import { waitingConfirmation } from "../../views/spaces/goals/goal-page/goal-waiting";
import { getGoalDoneConditionAction, reopenGoalAction } from "../actions/goal";
import { useGoalDecision } from "./goal-decision";
import { GoalDropDialog, GoalEditDialog } from "./goal-edit-drop";
import { GoalFinding } from "./goal-finding";
import { networkResult } from "./network-result";
import { GoalMakeRepeat } from "./goal-make-repeat";
import {
  defaultGoalTab,
  goalCanConfirm,
  goalIsReady,
  projectGoalChecks,
  projectGoalClaimText,
  projectGoalDetails,
  projectGoalSpendLines,
  projectGoalStanding,
  projectGoalStatus,
  projectGoalUpdates,
  projectGoalWork,
  projectGoalWorking,
} from "./goal-projection";
import type { TaskSpaceAccess } from "./task-projection";
import { usePhone } from "./use-phone";
import { useReadOnReturn } from "./use-read-on-return";

export interface GoalClientProps {
  namespaceId: string;
  scene: SceneNavigation;
  webBase: string;
  reader: string | undefined;
  accountId?: string;
  space: TaskSpaceAccess;
  spaceName?: string;
  goal: GoalRead;
  history?: GoalHistory;
  members?: readonly { id: string; name: string }[];
  today?: string;
  stepUpToken?: string;
  inboxNoticeHref?: string;
  clock: { locale: string; now: number; timeZone: string };
}

export function GoalClient({
  namespaceId,
  scene,
  webBase,
  reader,
  accountId,
  space,
  spaceName,
  goal,
  history,
  members = [],
  today,
  stepUpToken,
  inboxNoticeHref,
  clock,
}: GoalClientProps) {
  const t = useTranslations();
  const router = useRouter();
  const refresh = useAppRefresh();
  const phone = usePhone();
  const todayValue = today ?? new Date(clock.now).toISOString().slice(0, 10);
  const [prevState, setPrevState] = useState(goal.state);
  const [tab, setTab] = useState<GoalTab>(() => defaultGoalTab(goal));
  const [openCheck, setOpenCheck] = useState<string | undefined>();
  const [manual, setManual] = useState<{ label: string; value: string }>();
  const [reopenAcceptedState, setReopenAcceptedState] = useState<string>();
  const reopening = useRef(false);
  const reopenKeyRef = useRef<string | undefined>(undefined);
  const copyingDone = useRef(false);
  const {
    openDialog,
    closeDialog,
    openConfirm,
    dialog,
    decisionDialog,
    decisionStatus,
    decisionLocked,
    notice,
    setNotice,
    canWrite,
    canAct,
    currentHasWait,
    claimedCount,
  } = useGoalDecision(
    { namespaceId, scene, webBase, reader, space, goal, stepUpToken },
    phone,
  );
  useReadOnReturn(
    goal.state === "active" || goal.state === "proposed",
    refresh,
  );
  if (prevState !== goal.state) {
    setPrevState(goal.state);
    setTab(defaultGoalTab(goal));
    if (goal.state === "active") setReopenAcceptedState(undefined);
  }
  const checks = projectGoalChecks(t, goal, clock.locale, clock.timeZone, {
    namespace: scene.namespace,
    webBase,
    canCheck: canWrite,
    reader,
  });
  const checking =
    dialog?.kind === "check"
      ? checks.find(({ id }) => id === dialog.checkId)
      : undefined;
  const ready = goalIsReady(goal);
  const confirmable = goalCanConfirm(goal);
  const shortLinksOn = isReleased("short_links", scene.navigation.released);
  const goalHref = sceneRouteHref(webBase, scene, "goal", goal.key) ?? "";
  const inboxBase = isReleased("inbox", scene.navigation.released)
    ? basedRouteHref(webBase, "inbox")
    : undefined;
  function copyValue(value: string, copied: string, manualLabel: string) {
    setManual(undefined);
    void copyText(value).then(
      () => {
        setNotice(copied);
      },
      () => {
        setManual({ label: manualLabel, value });
      },
    );
  }
  const showNoAgent =
    canWrite && goal.no_agent && goal.state === "active" && !goal.pursuer;
  let waiting:
    (WaitingAction & { spaceId: string; goalId: string }) | undefined;
  if (canAct && confirmable && currentHasWait) {
    const canConfirmAction = claimedCount === 0 || Boolean(stepUpToken);
    const doneReport = goal.latest_update?.done
      ? goal.latest_update
      : undefined;
    const actor = doneReport ? (
      <AgentMark
        name={doneReport.agent.name}
        harness={doneReport.agent.vendor}
        provenance="declared"
        badge="corner"
        size="lg"
        hideName
      />
    ) : undefined;
    waiting = {
      spaceId: scene.spaceId,
      goalId: goal.id,
      ...waitingConfirmation(t, {
        goal: goal.title,
        agent: doneReport?.agent.name ?? "",
        actor,
        byline: doneReport?.agent.name ?? "",
        checkCount: goal.checks.length,
        unconfirmed: claimedCount,
        claimText: claimedCount > 0 ? projectGoalClaimText(goal) : undefined,
        hideFigure: true,
        phone,
        disabled: decisionLocked,
        onReview: () => {
          void openConfirm();
        },
        onNotYet: () => {
          openDialog({ kind: "not-yet" });
        },
      }),
    };
    if (!canConfirmAction) {
      waiting.actions = (
        <Button
          data-opens-decision=""
          size={phone ? "touch" : "lg"}
          disabled={decisionLocked}
          onClick={() => {
            openDialog({ kind: "not-yet" });
          }}
        >
          {t("web.goalPages.waiting.notYet")}
        </Button>
      );
    }
    if (decisionStatus && !dialog) {
      waiting.actions = (
        <>
          <OutcomeLine outcome={decisionStatus} />
          {waiting.actions}
        </>
      );
    }
  } else if (showNoAgent && goal.no_agent) {
    const { needs_connect, read_only, prompt } = goal.no_agent;
    const agentsHref = basedRouteHref(webBase, "my_agents");
    const canConnect =
      needs_connect &&
      Boolean(agentsHref) &&
      isReleased("my_agents", scene.navigation.released);
    const promptAddress = shortLinksOn && prompt ? prompt.short_link : goalHref;
    const promptText = prompt ? `${prompt.words} ${promptAddress}` : undefined;
    if (canConnect || promptText) {
      const actionTitle = canConnect
        ? t("web.goalPages.page.connectATool")
        : t("web.goalPages.page.startAnAgent");
      waiting = {
        spaceId: scene.spaceId,
        goalId: goal.id,
        id: "no-agent",
        offer: true,
        heading: t("web.goalPages.page.noAgentHeading"),
        title: actionTitle,
        short: actionTitle,
        openLabel: canConnect
          ? t("web.goalPages.page.connectYourTool")
          : t("web.goalPages.page.copyPrompt"),
        detail:
          needs_connect && read_only.length > 0 ? (
            <ul>
              {read_only.map((l, i) => (
                <li key={i}>{l}</li>
              ))}
            </ul>
          ) : undefined,
        actions:
          canConnect && agentsHref ? (
            <Button
              variant="primary"
              size={phone ? "touch" : "lg"}
              onClick={() => {
                router.push(
                  connectToolAddress(
                    agentsHref,
                    scene.namespace,
                    scene.spaceId,
                  ),
                );
              }}
            >
              {t("web.goalPages.page.connectYourTool")}
            </Button>
          ) : (
            <Button
              variant="primary"
              size={phone ? "touch" : "lg"}
              onClick={() => {
                copyValue(
                  promptText ?? "",
                  t("web.goalPages.page.promptCopied"),
                  t("web.goalPages.page.promptManual"),
                );
              }}
            >
              {t("web.goalPages.page.copyPrompt")}
            </Button>
          ),
      };
    }
  }

  const liveHref = sceneRouteHref(webBase, scene, "goal_live", goal.key);
  const copyDoneConditionOn = isReleased(
    "copy_done_condition",
    scene.navigation.released,
  );
  const handleCopyDoneCondition = () => {
    if (copyingDone.current) return;
    copyingDone.current = true;
    void networkResult(() =>
      getGoalDoneConditionAction({
        namespace: namespaceId,
        space: scene.spaceId,
        goal: goal.id,
      }),
    )
      .then((answer) => {
        if (!answer.ok) {
          setNotice(
            refusalText(t, answer) ??
              t("web.goalPages.page.decisionUnavailable"),
          );
          return;
        }
        copyValue(
          answer.value.text,
          t("web.goalPages.page.doneConditionCopied"),
          t("web.goalPages.page.doneConditionManual"),
        );
      })
      .catch(() => {
        setNotice(t("web.goalPages.page.decisionUnavailable"));
      })
      .finally(() => {
        copyingDone.current = false;
      });
  };
  const handleReopen = () => {
    if (reopening.current || reopenAcceptedState === goal.state) return;
    reopening.current = true;
    const key = reopenKeyRef.current ?? newIdempotencyKey();
    reopenKeyRef.current = key;
    void networkResult(() =>
      reopenGoalAction({
        namespace: namespaceId,
        space: scene.spaceId,
        goal: goal.id,
        idempotencyKey: key,
      }),
    )
      .then((answer) => {
        if (!answer.ok) {
          if (answer.code !== "unavailable") reopenKeyRef.current = undefined;
          setNotice(
            refusalText(t, answer) ?? t("web.goalPages.page.reopenFailed"),
          );
          if (answer.code === "goal.state_invalid") refresh();
          return;
        }
        setReopenAcceptedState(goal.state);
        reopenKeyRef.current = undefined;
        refresh();
      })
      .catch(() => {
        setNotice(t("web.goalPages.page.reopenFailed"));
      })
      .finally(() => {
        reopening.current = false;
      });
  };
  const historyHref = sceneRouteHref(webBase, scene, "goal_history", goal.key);
  const openLive = liveHref && {
    id: "open_live_view" as const,
    label: t("web.goalPages.page.openLiveView"),
    run: () => {
      router.push(liveHref);
    },
  };
  const canRepeat = canAct && goal.kind === "finite" && goal.state === "active";
  const menu = goalHref
    ? [
        ...(openLive ? [openLive] : []),
        ...(canAct && goal.state === "active"
          ? [
              {
                id: "edit" as const,
                label: t("web.goalPages.page.editGoal"),
                run: () => {
                  openDialog({ kind: "edit" });
                },
              },
            ]
          : []),
        ...(copyDoneConditionOn
          ? [
              {
                id: "copy_done_condition" as const,
                label: t("web.goalPages.page.copyDoneCondition"),
                run: handleCopyDoneCondition,
              },
            ]
          : []),
        ...(historyHref
          ? [
              {
                id: "history" as const,
                label: t("web.goalPages.page.historyMenu"),
                run: () => {
                  router.push(historyHref);
                },
              },
            ]
          : []),
        ...(canAct && (goal.state === "achieved" || goal.state === "dropped")
          ? [
              {
                id: "reopen" as const,
                label: t("web.goalPages.page.reopenGoal"),
                run: handleReopen,
              },
            ]
          : []),
        ...(canRepeat
          ? [
              {
                id: "make_repeat" as const,
                label: t("web.goalPages.actions.makeRepeatMenu"),
                run: () => {
                  openDialog({ kind: "make-repeat" });
                },
              },
            ]
          : []),
        {
          id: "copy_link" as const,
          label: t("web.goalPages.page.copyLink"),
          run: () => {
            copyValue(
              goalHref,
              t("web.goalPages.page.linkCopied"),
              t("web.goalPages.page.linkManual"),
            );
          },
        },
        ...(canAct && goal.state === "active"
          ? [
              {
                id: "drop" as const,
                label: t("web.goalPages.page.dropGoal"),
                run: () => {
                  openDialog({ kind: "drop" });
                },
              },
            ]
          : []),
      ]
    : [];

  const primarySpend =
    goal.spend.total !== null || goal.spend.budget !== null
      ? {
          used: goal.spend.total?.amount,
          limit: goal.spend.budget?.amount,
          currency: goal.spend.budget?.unit ?? goal.spend.total?.unit,
        }
      : undefined;

  const finalStep =
    goal.state !== "active" || goal.kind !== "finite" || (ready && canAct)
      ? undefined
      : canAct
        ? t("web.goalPages.page.finalStepYouWhenPass")
        : t("web.goalPages.page.finalStepOtherWhenPass", {
            owner: goal.owner.name,
          });
  const notYetPresent =
    goal.confirmation !== null && "not_yet" in goal.confirmation;
  const spaceBanner =
    inboxNoticeHref || notice || manual ? (
      <>
        {inboxNoticeHref && (
          <Notice role="status">
            <Link href={inboxNoticeHref}>
              {t("web.goalPages.page.reviewInInbox")}
            </Link>
          </Notice>
        )}
        {notice && <Notice role="status">{notice}</Notice>}
        {manual && <ManualCopy label={manual.label} value={manual.value} />}
      </>
    ) : undefined;
  const readyInfo =
    canAct && confirmable && currentHasWait
      ? {
          agent: goal.latest_update?.done
            ? goal.latest_update.agent.name
            : goal.pursuer?.agent.name,
          checkedCount: goal.checks.filter((c) => c.state === "passed").length,
          claimCount: claimedCount,
          totalCount: goal.checks.length,
        }
      : undefined;
  const tasksCount =
    goal.work.counts.planned +
    goal.work.counts.working +
    goal.work.counts.waiting +
    goal.work.counts.done +
    goal.work.counts.failed +
    goal.work.counts.canceled;
  const liveSpendLines = projectGoalSpendLines(t, goal);

  return (
    <>
      <GoalPageView
        {...scene}
        webBase={webBase}
        spaceName={spaceName}
        backHref={sceneRouteHref(webBase, scene, "goals")}
        goalKey={goal.key}
        goalId={goal.id}
        record={{ id: goal.id, key: goal.key, spaceId: goal.space.id }}
        phone={phone}
        now={clock.now}
        title={goal.title}
        tasksCount={tasksCount}
        readyInfo={readyInfo}
        liveSpendLines={liveSpendLines.length > 0 ? liveSpendLines : undefined}
        status={projectGoalStatus(t, goal, clock.locale, clock.timeZone, {
          onCheckAgain: notYetPresent
            ? () => {
                setTab("checks");
                if (goal.checks[0]) setOpenCheck(goal.checks[0].id);
              }
            : undefined,
        })}
        due={
          goal.terms.deadline
            ? { date: goal.terms.deadline, started: goal.created_at }
            : undefined
        }
        {...projectGoalStanding(t, goal, clock.locale)}
        spend={primarySpend}
        working={projectGoalWorking(t, goal, liveHref)}
        waiting={waiting}
        menu={menu}
        spaceBanner={spaceBanner}
        tab={tab}
        onTab={setTab}
        dialog={dialog}
        onDialog={(next) => {
          if (next) openDialog(next);
          else closeDialog();
        }}
        checks={{
          checks,
          openCheck,
          onOpenCheck: setOpenCheck,
          finalStep,
        }}
        updates={projectGoalUpdates(t, goal)}
        work={projectGoalWork(
          t,
          goal,
          scene.namespace,
          scene.spaceSlug,
          inboxBase,
          namespaceId,
        )}
        details={projectGoalDetails(
          t,
          goal,
          clock.locale,
          clock.timeZone,
          history,
        )}
        onNavigate={(href) => {
          router.push(href);
        }}
      />
      {checking && accountId && (
        <GoalFinding
          key={checking.id}
          namespaceId={namespaceId}
          scene={scene}
          webBase={webBase}
          accountId={accountId}
          goal={goal}
          check={checking}
          canWrite={canWrite}
          phone={phone}
          onClose={closeDialog}
        />
      )}
      {dialog?.kind === "edit" && canAct && goal.state === "active" && (
        <GoalEditDialog
          namespaceId={namespaceId}
          spaceId={scene.spaceId}
          goal={goal}
          released={scene.navigation.released}
          members={members}
          today={todayValue}
          locale={clock.locale}
          phone={phone}
          onClose={closeDialog}
          onRefresh={refresh}
        />
      )}
      {dialog?.kind === "drop" && canAct && goal.state === "active" && (
        <GoalDropDialog
          namespaceId={namespaceId}
          spaceId={scene.spaceId}
          goal={goal}
          phone={phone}
          onClose={closeDialog}
          onRefresh={refresh}
        />
      )}
      {dialog?.kind === "make-repeat" && (
        <GoalMakeRepeat
          namespaceId={namespaceId}
          spaceId={scene.spaceId}
          goal={goal}
          today={formats(clock.locale, clock.timeZone).isoDay(clock.now)}
          confirmationWaits={goal.waiting.some(
            (wait) => "request" in wait && wait.kind === "achievement",
          )}
          phone={phone}
          onClose={closeDialog}
        />
      )}
      {decisionDialog}
    </>
  );
}
