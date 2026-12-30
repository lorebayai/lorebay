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
import { routePath } from "../../routes";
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
  useGoalDecisionSubmission,
  type GoalDecisionOutcome,
} from "../../views/spaces/goals/confirm-achieved/confirm-achieved-view";
import { ReasonDecision } from "../../views/spaces/goals/confirm-achieved/reason-decision";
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
  projectGoalChecks,
  projectGoalDetails,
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
  const [tab, setTab] = useState<GoalTab>(() => defaultGoalTab(goal));
  const [dialog, setDialog] = useState<GoalDialog | undefined>();
  const [dialogKey, setDialogKey] = useState(() => newIdempotencyKey());
  const [dialogRevision, setDialogRevision] = useState(goal.revision);
  const [openCheck, setOpenCheck] = useState<string | undefined>();
  const [preview, setPreview] = useState<GoalConfirmation | undefined>();
  const [notice, setNotice] = useState<string | undefined>();
  const [manual, setManual] = useState<
    { label: string; value: string } | undefined
  >();

  useReadOnReturn(goal.state === "active", refresh);
  if (dialog && dialogRevision !== goal.revision) {
    setDialog(undefined);
    setPreview(undefined);
    setNotice(t("web.goalPages.page.decisionChanged"));
  }

  const submission = useGoalDecisionSubmission(
    `${goal.id}:${dialog?.kind ?? "none"}:${dialogKey}`,
    { retryOnUnknown: true },
  );
  const canWrite =
    canActInSpace(space) &&
    Boolean(scene.navigation.permissions?.has("write_content"));
  const canAct = canWrite && goal.owner.id === reader;
  const achievement = achievementRequestFor(goal, reader);
  const everyPassed =
    goal.checks.length > 0 &&
    goal.checks.every(
      (c) => c.state === "passed" || c.state === "claimed_pass",
    );
  const claimedCount = goal.checks.filter(
    (c) => c.state === "claimed_pass",
  ).length;
  const goalHref = sceneRouteHref(webBase, scene, "goal", goal.key) ?? "";
  const checksSnap = () =>
    goal.checks.map(({ id, state, wording_version }) => ({
      id,
      state,
      wording_version,
    }));

  function openDialog(next: GoalDialog) {
    setNotice(undefined);
    setPreview(undefined);
    setDialogKey(newIdempotencyKey());
    setDialogRevision(goal.revision);
    setDialog(next);
  }
  function closeDialog() {
    setDialog(undefined);
    setPreview(undefined);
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
  function onFailure(
    result: Extract<ActionResult, { ok: false }> | undefined,
  ): GoalDecisionOutcome {
    if (!result) {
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
  async function runWrite(call: Promise<ActionResult<{ done: true }>>) {
    const answer = await call.catch(() => undefined);
    if (answer?.ok) {
      closeDialog();
      refresh();
      return undefined;
    }
    return onFailure(answer);
  }
  async function openConfirm() {
    if (!achievement) return;
    if (claimedCount > 0) {
      if (stepUpToken)
        router.push(routePath("request_link", { token: stepUpToken }));
      return;
    }
    openDialog({ kind: "confirm" });
    const answer = await previewConfirmGoalAction({
      namespace: namespaceId,
      space: scene.spaceId,
      goal: goal.id,
      request: achievement.request.id,
      revision: goal.revision,
    }).catch(() => undefined);
    if (answer?.ok) {
      setPreview(answer.value);
      return;
    }
    closeDialog();
    const out = onFailure(answer);
    setNotice(out.message);
  }

  let waiting:
    (WaitingAction & { spaceId: string; goalId: string }) | undefined;
  if (
    canAct &&
    goal.kind === "finite" &&
    goal.state === "active" &&
    everyPassed &&
    achievement &&
    (claimedCount === 0 || Boolean(stepUpToken))
  ) {
    const actor = goal.pursuer ? (
      <AgentMark
        name={goal.pursuer.agent.name}
        harness={goal.pursuer.agent.vendor}
        provenance="declared"
      />
    ) : undefined;
    waiting = {
      spaceId: scene.spaceId,
      goalId: goal.id,
      ...waitingConfirmation(t, {
        goal: goal.title,
        agent: goal.pursuer?.agent.name ?? "",
        actor,
        byline: goal.pursuer?.agent.name ?? "",
        checkCount: goal.checks.length,
        unconfirmed: claimedCount,
        phone,
        onReview: () => void openConfirm(),
        onNotYet: () => {
          openDialog({ kind: "not-yet" });
        },
      }),
    };
  } else if (
    canWrite &&
    goal.no_agent &&
    goal.state === "active" &&
    !goal.pursuer
  ) {
    const { needs_connect, read_only, prompt, line } = goal.no_agent;
    const agentsHref = basedRouteHref(webBase, "my_agents");
    const connectHref =
      needs_connect &&
      agentsHref &&
      isReleased("my_agents", scene.navigation.released)
        ? connectToolAddress(agentsHref, scene.namespace, scene.spaceId)
        : undefined;
    const promptText = prompt
      ? `${prompt.words} ${prompt.short_link}`
      : undefined;
    if (connectHref || promptText) {
      waiting = {
        spaceId: scene.spaceId,
        goalId: goal.id,
        id: "no-agent",
        offer: true,
        heading: t("web.goalPages.page.noAgentHeading"),
        title: line,
        short: line,
        openLabel: connectHref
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
        actions: connectHref ? (
          <Button
            variant="primary"
            size={phone ? "touch" : "lg"}
            render={<Link href={connectHref} />}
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
              goal.short_link || goalHref,
              t("web.goalPages.page.linkCopied"),
              t("web.goalPages.page.linkManual"),
            );
          },
        },
      ]
    : [];

  const spend =
    goal.spend.total !== null || goal.spend.budget !== null
      ? {
          used: goal.spend.total?.amount,
          limit: goal.spend.budget?.amount,
          currency: goal.spend.budget?.unit ?? goal.spend.total?.unit,
        }
      : undefined;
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
        status={projectGoalStatus(
          t,
          goal,
          clock.locale,
          clock.timeZone,
          waiting?.id === "no-agent",
        )}
        due={
          goal.terms.deadline
            ? { date: goal.terms.deadline, started: goal.created_at }
            : undefined
        }
        spend={spend}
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
          checks: projectGoalChecks(goal, clock.locale, clock.timeZone),
          openCheck,
          onOpenCheck: setOpenCheck,
        }}
        updates={projectGoalUpdates(t, goal)}
        work={projectGoalWork(goal, scene.namespace, scene.spaceSlug)}
        details={projectGoalDetails(t, goal, clock.locale)}
        onNavigate={(href) => {
          router.push(href);
        }}
      />
      {dialog?.kind === "confirm" && achievement && preview && (
        <ConfirmAchievedView
          key={`${dialogKey}:${String(preview.revision)}`}
          {...scene}
          webBase={webBase}
          goalKey={goal.key}
          goalId={goal.id}
          subject={{
            kind: "request",
            requestId: achievement.request.id,
            spaceId: scene.spaceId,
            goalId: goal.id,
            goalKey: goal.key,
            revision: preview.revision,
          }}
          authority={{ confirm: canAct, notYet: canAct }}
          context={`${goal.key} ${goal.title}`}
          agent={goal.pursuer?.agent.name ?? ""}
          preview={preview}
          retryOnUnknown
          phone={phone}
          onClose={closeDialog}
          onConfirm={({ passes }) =>
            runWrite(
              confirmGoalAction({
                namespace: namespaceId,
                space: scene.spaceId,
                goal: goal.id,
                request: achievement.request.id,
                revision: preview.revision,
                passes: [...passes],
                idempotencyKey: dialogKey,
              }),
            )
          }
          onNotYet={({ reason }) =>
            runWrite(
              notYetGoalAction({
                namespace: namespaceId,
                space: scene.spaceId,
                goal: goal.id,
                request: achievement.request.id,
                reason,
                revision: preview.revision,
                checks: checksSnap(),
                idempotencyKey: dialogKey,
              }),
            )
          }
        />
      )}
      {dialog?.kind === "not-yet" && achievement && (
        <ReasonDecision
          key={dialogKey}
          title={t("web.goals.confirmAchieved.notYetTitle")}
          context={`${goal.key} ${goal.title}`}
          label={t("web.goals.confirmAchieved.whatRemains")}
          submit={t("web.goals.confirmAchieved.keepGoalOpen")}
          hint={
            goal.pursuer
              ? t("web.goals.confirmAchieved.notYetHint", {
                  agent: `\u2068${goal.pursuer.agent.name}\u2069`,
                })
              : undefined
          }
          phone={phone}
          disabled={submission.pending}
          onClose={closeDialog}
          onSend={(reason) => {
            submission.submit(() =>
              runWrite(
                notYetGoalAction({
                  namespace: namespaceId,
                  space: scene.spaceId,
                  goal: goal.id,
                  request: achievement.request.id,
                  reason,
                  revision: goal.revision,
                  checks: checksSnap(),
                  idempotencyKey: dialogKey,
                }),
              ),
            );
          }}
        >
          <GoalDecisionNotice outcome={submission.outcome} />
        </ReasonDecision>
      )}
    </>
  );
}
