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
import type { GoalConfirmation } from "../../api/goal-confirmation";
import type { GoalRead } from "../../api/goals";
import { isReleased } from "../../capabilities";
import {
  newIdempotencyKey,
  refusalText,
  type ActionResult,
} from "../../shell/action-result";
import { copyText } from "../../shell/copy-text";
import { useAppRefresh } from "../../shell/navigation";
import {
  basedRouteHref,
  connectToolAddress,
  sceneRouteHref,
  type SceneNavigation,
} from "../../shell/route-navigation";
import {
  ConfirmAchievedView,
  GoalDecisionNotice,
  type GoalDecisionOutcome,
} from "../../views/spaces/goals/confirm-achieved/confirm-achieved-view";
import { ReasonDecision } from "../../views/spaces/goals/confirm-achieved/reason-decision";
import {
  Cancel,
  DecisionShell,
} from "../../views/spaces/goals/decision-shell/decision-shell";
import type {
  GoalDialog,
  GoalTab,
} from "../../views/spaces/goals/goal-page/goal-model";
import { GoalPageView } from "../../views/spaces/goals/goal-page/goal-page-view";
import { waitingConfirmation } from "../../views/spaces/goals/goal-page/goal-waiting";
import {
  confirmGoalAction,
  notYetGoalAction,
  previewConfirmGoalAction,
} from "../actions/goal";
import {
  achievementRequestFor,
  defaultGoalTab,
  goalCanConfirm,
  goalIsReady,
  hasGoalBackedWait,
  projectGoalChecks,
  projectGoalClaimText,
  projectGoalDetails,
  projectGoalSpendLines,
  projectGoalStatus,
  projectGoalUpdates,
  projectGoalWork,
  projectGoalWorking,
} from "./goal-projection";
import { refreshErrorCodes } from "./request-decision";
import { canActInSpace, type TaskSpaceAccess } from "./task-projection";
import { usePhone } from "./use-phone";
import { useReadOnReturn } from "./use-read-on-return";

const goalRefreshCodes = new Set([
  ...refreshErrorCodes,
  "goal.check_changed",
  "goal.state_invalid",
  "goal.not_ready",
  "space.held",
  "space.archived",
]);

export interface GoalClientProps {
  namespaceId: string;
  scene: SceneNavigation;
  webBase: string;
  reader: string | undefined;
  space: TaskSpaceAccess;
  spaceName?: string;
  goal: GoalRead;
  stepUpToken?: string;
  inboxNoticeHref?: string;
  clock: { locale: string; now: number; timeZone: string };
}

type CheckSnap = { id: string; state: string; wording_version: number };
type RetryPayload =
  | {
      kind: "confirm";
      requestId?: string;
      reviewedGoalRevision: number;
      requestRevision: number;
      checks: CheckSnap[];
      passes: string[];
    }
  | {
      kind: "not-yet";
      requestId?: string;
      reviewedGoalRevision: number;
      checks: CheckSnap[];
      reason: string;
    };

type Attempt = {
  payload: RetryPayload;
  key: string;
  pending: boolean;
  dialogId: string;
  outcome?: GoalDecisionOutcome;
};

function samePayload(a: RetryPayload, b: RetryPayload): boolean {
  if (a.kind !== b.kind || a.requestId !== b.requestId) return false;
  if (a.reviewedGoalRevision !== b.reviewedGoalRevision) return false;
  if (JSON.stringify(a.checks) !== JSON.stringify(b.checks)) return false;
  if (a.kind === "confirm" && b.kind === "confirm") {
    return (
      a.requestRevision === b.requestRevision &&
      JSON.stringify(a.passes) === JSON.stringify(b.passes)
    );
  }
  return a.kind === "not-yet" && b.kind === "not-yet" && a.reason === b.reason;
}

export function GoalClient({
  namespaceId,
  scene,
  webBase,
  reader,
  space,
  spaceName,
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
  const [dialogState, setDialogState] = useState<
    { id: string; revision: number; dialog: GoalDialog } | undefined
  >();
  const dialog = dialogState?.dialog;
  const dialogId = dialogState?.id ?? "";
  const dialogRevision = dialogState?.revision ?? goal.revision;
  const [openCheck, setOpenCheck] = useState<string | undefined>();
  const [previewState, setPreviewState] = useState<
    { dialogId: string; value: GoalConfirmation } | undefined
  >();
  const [dialogOutcome, setDialogOutcome] = useState<
    { dialogId: string; outcome: GoalDecisionOutcome } | undefined
  >();
  const [notice, setNotice] = useState<string | undefined>();
  const [manual, setManual] = useState<
    { label: string; value: string } | undefined
  >();
  const [attempt, setAttempt] = useState<Attempt | undefined>();
  const preview =
    previewState?.dialogId === dialogId ? previewState.value : undefined;

  useReadOnReturn(
    goal.state === "active" || goal.state === "proposed",
    refresh,
  );
  if (prevState !== goal.state) {
    setPrevState(goal.state);
    setTab(defaultGoalTab(goal));
  }
  const currentAchievement = achievementRequestFor(goal, reader);
  const currentHasWait =
    currentAchievement !== undefined || hasGoalBackedWait(goal);
  const activeRequestId = currentAchievement?.request.id;
  const currentChecks = goal.checks.map(({ id, state, wording_version }) => ({
    id,
    state,
    wording_version,
  }));
  const unknownAttemptSuperseded =
    attempt !== undefined &&
    !attempt.pending &&
    attempt.outcome?.kind === "unknown" &&
    (goal.revision !== attempt.payload.reviewedGoalRevision ||
      activeRequestId !== attempt.payload.requestId ||
      JSON.stringify(currentChecks) !== JSON.stringify(attempt.payload.checks));
  if (unknownAttemptSuperseded) {
    setAttempt(undefined);
    setNotice(t("web.goalPages.page.decisionChanged"));
  }
  if (
    dialogState &&
    dialogState.revision !== goal.revision &&
    !attempt?.pending
  ) {
    setDialogState(undefined);
    setPreviewState(undefined);
    setDialogOutcome(undefined);
    setNotice(t("web.goalPages.page.decisionChanged"));
  }

  const canWrite =
    canActInSpace(space) &&
    Boolean(scene.navigation.permissions?.has("write_content"));
  const canAct = canWrite && goal.owner.id === reader;
  const achievement = achievementRequestFor(goal, reader);
  const ready = goalIsReady(goal);
  const confirmable = goalCanConfirm(goal);
  const claimedCount = goal.checks.filter(
    (c) => c.state === "claimed_pass",
  ).length;
  const requestsOn = isReleased(
    "achievement_requests",
    scene.navigation.released,
  );
  const shortLinksOn = isReleased("short_links", scene.navigation.released);
  const goalHref = sceneRouteHref(webBase, scene, "goal", goal.key) ?? "";
  const inboxBase = isReleased("inbox", scene.navigation.released)
    ? basedRouteHref(webBase, "inbox")
    : undefined;
  const checksSnap = (): CheckSnap[] =>
    goal.checks.map(({ id, state, wording_version }) => ({
      id,
      state,
      wording_version,
    }));

  function openDialog(next: GoalDialog) {
    if (attempt?.pending && attempt.payload.requestId === activeRequestId) {
      setNotice(t("web.goalPages.page.pendingDecision"));
      return undefined;
    }
    const nextId = newIdempotencyKey();
    setNotice(undefined);
    setPreviewState(undefined);
    setDialogOutcome(undefined);
    setDialogState({ id: nextId, revision: goal.revision, dialog: next });
    return nextId;
  }
  function closeDialog() {
    setDialogState(undefined);
    setPreviewState(undefined);
    setDialogOutcome(undefined);
  }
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
  function classifyFailure(
    result: Extract<ActionResult, { ok: false }> | undefined,
  ): GoalDecisionOutcome {
    if (!result || result.code === "unavailable") {
      refresh();
      return {
        kind: "unknown",
        message: t("web.goalPages.page.decisionUnknown"),
      };
    }
    if (goalRefreshCodes.has(result.code)) refresh();
    return {
      kind: "refused",
      message:
        refusalText(t, result) ??
        t("web.goalPages.page.decisionUnavailable", { brand: t("brand") }),
    };
  }
  async function sendDecision(
    payload: RetryPayload,
  ): Promise<GoalDecisionOutcome | undefined> {
    if (attempt?.pending && attempt.payload.requestId === payload.requestId) {
      return {
        kind: "refused",
        message: t("web.goalPages.page.pendingDecision"),
      };
    }
    if (
      attempt?.outcome?.kind === "unknown" &&
      attempt.payload.requestId === payload.requestId &&
      !samePayload(attempt.payload, payload)
    ) {
      const outcome: GoalDecisionOutcome = {
        kind: "refused",
        message: t("web.goalPages.page.retryPendingDecision"),
      };
      setDialogOutcome({ dialogId, outcome });
      refresh();
      return outcome;
    }
    const key =
      attempt?.outcome?.kind === "unknown" &&
      samePayload(attempt.payload, payload)
        ? attempt.key
        : newIdempotencyKey();
    const currentDialog = dialogId;
    setDialogOutcome(undefined);
    setAttempt({ payload, key, pending: true, dialogId: currentDialog });
    const req =
      payload.kind === "confirm"
        ? confirmGoalAction({
            namespace: namespaceId,
            space: scene.spaceId,
            goal: goal.id,
            request: payload.requestId,
            reviewedGoalRevision: payload.reviewedGoalRevision,
            requestRevision: payload.requestRevision,
            checks: payload.checks,
            passes: payload.passes,
            idempotencyKey: key,
          })
        : notYetGoalAction({
            namespace: namespaceId,
            space: scene.spaceId,
            goal: goal.id,
            request: payload.requestId,
            reason: payload.reason,
            reviewedGoalRevision: payload.reviewedGoalRevision,
            checks: payload.checks,
            idempotencyKey: key,
          });
    const answer = await req.catch(() => undefined);
    if (answer?.ok) {
      setAttempt(undefined);
      setDialogState((current) =>
        current?.id === currentDialog ? undefined : current,
      );
      setPreviewState((current) =>
        current?.dialogId === currentDialog ? undefined : current,
      );
      setDialogOutcome((current) =>
        current?.dialogId === currentDialog ? undefined : current,
      );
      refresh();
      return undefined;
    }
    const outcome = classifyFailure(answer);
    setDialogOutcome({ dialogId: currentDialog, outcome });
    setAttempt(
      outcome.kind === "unknown"
        ? { payload, key, pending: false, dialogId: currentDialog, outcome }
        : undefined,
    );
    return outcome;
  }
  async function openConfirm() {
    if (!currentHasWait) return;
    if (claimedCount > 0) {
      if (stepUpToken) {
        const href = basedRouteHref(webBase, "request_link", {
          token: stepUpToken,
        });
        if (href) router.push(href);
      }
      return;
    }
    const sentDialog = openDialog({ kind: "confirm" });
    if (!sentDialog) return;
    const answer = await previewConfirmGoalAction({
      namespace: namespaceId,
      space: scene.spaceId,
      goal: goal.id,
      ...(activeRequestId ? { request: activeRequestId } : {}),
    }).catch(() => undefined);
    if (answer?.ok) {
      if (
        attempt &&
        !attempt.pending &&
        attempt.outcome?.kind === "unknown" &&
        attempt.payload.kind === "confirm" &&
        attempt.payload.requestId === activeRequestId &&
        attempt.payload.requestRevision !== answer.value.revision
      ) {
        setAttempt(undefined);
      }
      setPreviewState((current) =>
        current?.dialogId === sentDialog
          ? current
          : { dialogId: sentDialog, value: answer.value },
      );
      return;
    }
    setDialogState((current) =>
      current?.id === sentDialog ? undefined : current,
    );
    setNotice(classifyFailure(answer).message);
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

  const menu = goalHref
    ? [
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
  const savedNotYetOutcome =
    !unknownAttemptSuperseded &&
    attempt &&
    !attempt.pending &&
    attempt.outcome?.kind === "unknown" &&
    attempt.payload.kind === "not-yet" &&
    attempt.payload.requestId === activeRequestId
      ? attempt.outcome
      : undefined;
  const savedNotYetReason =
    !unknownAttemptSuperseded &&
    attempt &&
    !attempt.pending &&
    attempt.outcome?.kind === "unknown" &&
    attempt.payload.kind === "not-yet" &&
    attempt.payload.requestId === activeRequestId
      ? attempt.payload.reason
      : undefined;
  const currentOutcome =
    dialogOutcome?.dialogId === dialogId
      ? dialogOutcome.outcome
      : dialog?.kind === "not-yet"
        ? savedNotYetOutcome
        : undefined;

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
        dateLabel={
          !goal.terms.deadline && goal.terms.period
            ? t("web.goalPages.page.everyPeriod", {
                code: goal.terms.period,
                value: goal.terms.period,
              })
            : undefined
        }
        spend={primarySpend}
        working={projectGoalWorking(t, goal)}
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
      {dialog?.kind === "confirm" && currentHasWait && preview && (
        <ConfirmAchievedView
          key={`${dialogId}:${String(preview.revision)}`}
          {...scene}
          webBase={webBase}
          goalKey={goal.key}
          goalId={goal.id}
          subject={
            requestsOn && achievement
              ? {
                  kind: "request",
                  requestId: achievement.request.id,
                  spaceId: scene.spaceId,
                  goalId: goal.id,
                  goalKey: goal.key,
                  revision: preview.revision,
                }
              : {
                  kind: "goal",
                  spaceId: scene.spaceId,
                  goalId: goal.id,
                  goalKey: goal.key,
                  revision: preview.revision,
                }
          }
          authority={{ confirm: canAct, notYet: canAct }}
          context={`${goal.key} ${goal.title}`}
          agent={goal.pursuer?.agent.name ?? ""}
          preview={preview}
          retryOnUnknown
          phone={phone}
          fallback={
            <DecisionShell
              title={t("web.goals.confirmAchieved.title")}
              context={`${goal.key} ${goal.title}`}
              phone={phone}
              onClose={closeDialog}
              actions={<Cancel phone={phone} onClick={closeDialog} />}
            >
              <Notice role="status">
                {t("web.goalPages.page.decisionUnavailable", {
                  brand: t("brand"),
                })}
              </Notice>
            </DecisionShell>
          }
          onClose={closeDialog}
          onConfirm={({ passes }) =>
            sendDecision({
              kind: "confirm",
              requestId: activeRequestId,
              reviewedGoalRevision: dialogRevision,
              requestRevision: preview.revision,
              checks: checksSnap(),
              passes: [...passes],
            })
          }
          onNotYet={({ reason }) =>
            sendDecision({
              kind: "not-yet",
              requestId: activeRequestId,
              reviewedGoalRevision: dialogRevision,
              checks: checksSnap(),
              reason,
            })
          }
        />
      )}
      {dialog?.kind === "not-yet" && currentHasWait && (
        <ReasonDecision
          key={dialogId}
          title={t("web.goals.confirmAchieved.notYetTitle")}
          context={`${goal.key} ${goal.title}`}
          label={t("web.goals.confirmAchieved.whatRemains")}
          submit={t("web.goals.confirmAchieved.keepGoalOpen")}
          initialReason={savedNotYetReason}
          hint={
            goal.pursuer
              ? t("web.goals.confirmAchieved.notYetHint", {
                  agent: `\u2068${goal.pursuer.agent.name}\u2069`,
                })
              : undefined
          }
          phone={phone}
          disabled={
            attempt?.pending && attempt.payload.requestId === activeRequestId
          }
          onClose={closeDialog}
          onSend={(reason) => {
            void sendDecision({
              kind: "not-yet",
              requestId: activeRequestId,
              reviewedGoalRevision: dialogRevision,
              checks: checksSnap(),
              reason,
            });
          }}
        >
          <GoalDecisionNotice outcome={currentOutcome} />
        </ReasonDecision>
      )}
    </>
  );
}
