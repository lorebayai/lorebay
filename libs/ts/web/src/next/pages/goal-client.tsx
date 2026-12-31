"use client";

import { useTranslations } from "#translator";
import { AgentMark } from "@lorebay/ui/agent-mark";
import { Button } from "@lorebay/ui/button";
import { Link } from "@lorebay/ui/link";
import { ManualCopy } from "@lorebay/ui/manual-copy";
import { Notice } from "@lorebay/ui/notice";
import type { WaitingAction } from "@lorebay/ui/waiting-card";
import { useRouter } from "next/navigation";
import { useState } from "react";
import type { GoalRead } from "../../api/goals";
import { isReleased } from "../../capabilities";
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
import { useGoalDecision } from "./goal-decision";
import {
  defaultGoalTab,
  goalCanConfirm,
  goalIsReady,
  projectGoalChecks,
  projectGoalClaimText,
  projectGoalDetails,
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
  space: TaskSpaceAccess;
  goal: GoalRead;
  stepUpToken?: string;
  inboxNoticeHref?: string;
  clock: { locale: string; now: number; timeZone: string };
}

export function GoalClient({
  namespaceId,
  scene,
  webBase,
  reader,
  space,
  goal,
  stepUpToken,
  inboxNoticeHref,
  clock,
}: GoalClientProps) {
  const t = useTranslations();
  const router = useRouter();
  const refresh = useAppRefresh();
  const phone = usePhone();
  const [prevState, setPrevState] = useState(goal.state);
  const [tab, setTab] = useState<GoalTab>(() => defaultGoalTab(goal));
  const [openCheck, setOpenCheck] = useState<string | undefined>();
  const [manual, setManual] = useState<{ label: string; value: string }>();
  const {
    openDialog,
    closeDialog,
    openConfirm,
    dialog,
    decisionDialog,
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
  }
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
          onClick={() => {
            openDialog({ kind: "not-yet" });
          }}
        >
          {t("web.goalPages.waiting.notYet")}
        </Button>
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
  const openLive = liveHref && {
    id: "open_live_view" as const,
    label: t("web.goalPages.page.openLiveView"),
    run: () => {
      router.push(liveHref);
    },
  };
  const menu = goalHref
    ? [
        ...(openLive ? [openLive] : []),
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

  const checkTabLabel =
    ready ||
    goal.state === "achieved" ||
    goal.state === "dropped" ||
    goal.kind === "standing"
      ? t("web.goalPages.page.tabChecksLabel")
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
  return (
    <>
      <GoalPageView
        {...scene}
        webBase={webBase}
        goalKey={goal.key}
        goalId={goal.id}
        record={{ id: goal.id, key: goal.key, spaceId: goal.space.id }}
        phone={phone}
        now={clock.now}
        title={goal.title}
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
        spend={primarySpend}
        working={projectGoalWorking(
          t,
          goal,
          goal.doing_now ||
            Object.values(goal.work.counts).some((count) => count > 0)
            ? liveHref
            : undefined,
        )}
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
        checkTabLabel={checkTabLabel}
        checks={{
          checks: projectGoalChecks(t, goal, clock.locale, clock.timeZone),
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
        details={projectGoalDetails(t, goal, clock.locale, clock.timeZone)}
        onNavigate={(href) => {
          router.push(href);
        }}
      />
      {decisionDialog}
    </>
  );
}
