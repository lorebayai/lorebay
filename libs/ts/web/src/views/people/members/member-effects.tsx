"use client";

import { useTranslations } from "#translator";
import { ConfirmDialog } from "@lorebay/ui/confirm-dialog";
import { Notice } from "@lorebay/ui/notice";
import { OutcomeLine, type WriteOutcome } from "@lorebay/ui/outcome-line";
import type { Translate } from "@lorebay/ui/messages";
import {
  PassesOn,
  type AlsoEndsRow,
  type PassesOnRow,
} from "../../../shell/passes-on";
import { peopleText, type RemovalImpact } from "./model";
import styles from "./members.module.css";

const isolate = (t: Translate, value: string) =>
  `\u2068${peopleText(t, value)}\u2069`;

function hasPreviewEffects(impact: RemovalImpact) {
  return Boolean(
    impact.access !== undefined ||
    impact.agents?.length ||
    impact.tokens ||
    impact.cliSignIns ||
    impact.webhooks ||
    impact.goals?.length ||
    impact.requests?.length ||
    impact.withdrawnRequests?.length ||
    impact.privateTasks ||
    impact.privateGoals?.goals ||
    impact.privateRequests?.requests ||
    impact.privateRequests?.unassigned ||
    impact.spaceOwners?.length ||
    impact.privateSpaceOwners?.spaces ||
    impact.hostLines?.length,
  );
}

function buildSummaryAndAlsoEnds(
  t: Translate,
  name: string,
  organization: string,
  impact: RemovalImpact,
): { description: string; alsoEnds: AlsoEndsRow[] } {
  const agents = impact.agents ?? [];
  let tasksCanceled = impact.privateTasks?.tasks ?? 0;
  let plannedTasks = impact.privateTasks?.plannedTasks ?? 0;
  let pursuits = impact.privateTasks?.pursuits ?? 0;
  let withdrawn = impact.privateTasks?.taskRequests ?? 0;
  for (const agent of agents) {
    tasksCanceled += agent.tasks ?? 0;
    plannedTasks += agent.plannedTasks ?? 0;
    pursuits += agent.pursuits ?? 0;
    withdrawn += agent.taskRequests ?? 0;
  }
  withdrawn += (impact.withdrawnRequests ?? []).reduce(
    (sum, item) => sum + item.count,
    0,
  );
  const unassigned =
    (impact.privateRequests?.unassigned ?? 0) +
    (impact.requests ?? [])
      .filter((req) => req.recipient === null)
      .reduce((sum, req) => sum + (req.count ?? 1), 0);

  const sentences: string[] = [
    impact.access !== undefined
      ? peopleText(t, impact.access)
      : t("web.people.memberEffects.losesAccess", {
          name: isolate(t, name),
          organization: isolate(t, organization),
        }),
  ];
  const singleAgent = agents.length === 1 ? agents[0] : undefined;
  if (singleAgent && tasksCanceled > 0) {
    sentences.push(
      t("web.people.memberEffects.agentStopsAndTasks", {
        agent: isolate(t, singleAgent.agent.name),
        tasks: tasksCanceled,
      }),
    );
  } else if (agents.length > 1 && tasksCanceled > 0) {
    sentences.push(
      t("web.people.memberEffects.agentsStopAndTasks", {
        count: agents.length,
        tasks: tasksCanceled,
      }),
    );
  } else if (singleAgent) {
    sentences.push(
      t("web.people.memberEffects.agentStops", {
        agent: isolate(t, singleAgent.agent.name),
      }),
    );
  } else if (agents.length > 1) {
    sentences.push(
      t("web.people.memberEffects.agentsStop", { count: agents.length }),
    );
  } else if (tasksCanceled > 0) {
    sentences.push(
      t("web.people.memberEffects.tasksCanceledOnly", { count: tasksCanceled }),
    );
  }

  if (withdrawn > 0 && unassigned > 0) {
    sentences.push(
      t("web.people.memberEffects.requestsWithdrawnAndUnassigned", {
        withdrawn,
        unassigned,
      }),
    );
  } else if (withdrawn > 0) {
    sentences.push(
      t("web.people.memberEffects.requestsWithdrawn", { count: withdrawn }),
    );
  } else if (unassigned > 0) {
    sentences.push(
      t("web.people.memberEffects.requestsUnassigned", { count: unassigned }),
    );
  }

  const alsoEnds: AlsoEndsRow[] = [];
  if (plannedTasks > 0) {
    alsoEnds.push({
      id: "planned-tasks",
      label: t("web.people.memberEffects.plannedTasksLabel"),
      value: String(plannedTasks),
    });
  }
  if (pursuits > 0) {
    alsoEnds.push({
      id: "goals-released",
      label: t("web.people.memberEffects.goalsReleasedLabel"),
      value: String(pursuits),
    });
  }
  if (impact.tokens) {
    alsoEnds.push({
      id: "tokens",
      label: t("web.people.memberEffects.tokensLabel"),
      value: String(impact.tokens),
    });
  }
  if (impact.cliSignIns) {
    alsoEnds.push({
      id: "cli-sign-ins",
      label: t("web.people.memberEffects.cliSignInsLabel"),
      value: String(impact.cliSignIns),
    });
  }
  if (impact.webhooks) {
    alsoEnds.push({
      id: "webhooks",
      label: t("web.people.memberEffects.webhooksLabel"),
      value: String(impact.webhooks),
    });
  }
  return { description: sentences.join(" "), alsoEnds };
}

function buildPassesOnRows(
  t: Translate,
  impact: RemovalImpact,
  viewerId: string,
): PassesOnRow[] {
  const rows: PassesOnRow[] = [];
  for (const space of impact.spaceOwners ?? []) {
    const gaining = new Set(space.private ? (space.gainingOwnerIds ?? []) : []);
    rows.push({
      kind: "space",
      id: space.id,
      name: peopleText(t, space.name),
      isPrivate: Boolean(space.private),
      owners: space.owners.map((owner) => ({
        id: owner.id,
        name:
          owner.id === viewerId
            ? t("web.people.memberEffects.youLabel")
            : peopleText(t, owner.name),
        username: owner.id === viewerId ? undefined : owner.username,
        gainsAccess: gaining.has(owner.id),
      })),
    });
  }
  for (const goal of impact.goals ?? []) {
    const isYou = Boolean(goal.recipientId && goal.recipientId === viewerId);
    rows.push({
      kind: "goal",
      id: goal.id,
      title: peopleText(t, goal.name),
      spaceName: goal.spaceName ? peopleText(t, goal.spaceName) : undefined,
      recipient: {
        id: goal.recipientId ?? `name:${goal.recipient}`,
        name: isYou
          ? t("web.people.memberEffects.youLabel")
          : peopleText(t, goal.recipient),
        username: isYou ? undefined : goal.recipientUsername,
      },
    });
  }
  let assignedRequests = 0;
  const requestRecipients = new Map<
    string,
    { id: string; name: string; username?: string }
  >();
  for (const req of impact.requests ?? []) {
    if (req.recipient === null) continue;
    assignedRequests += req.count ?? 1;
    const isYou = Boolean(req.recipientId && req.recipientId === viewerId);
    const id = req.recipientId ?? `name:${req.recipient}`;
    if (!requestRecipients.has(id)) {
      requestRecipients.set(id, {
        id,
        name: isYou
          ? t("web.people.memberEffects.youLabel")
          : peopleText(t, req.recipient),
        username: isYou ? undefined : req.recipientUsername,
      });
    }
  }
  if (assignedRequests > 0) {
    rows.push({
      kind: "requests",
      id: "requests",
      count: assignedRequests,
      recipients: [...requestRecipients.values()],
    });
  }
  const privateYours = impact.privateSpaceOwners?.yours ?? 0;
  const privateOthers = Math.max(
    0,
    (impact.privateSpaceOwners?.spaces ?? 0) - privateYours,
  );
  if (privateYours > 0) {
    rows.push({
      kind: "hidden-space",
      id: "private-spaces-yours",
      count: privateYours,
      toYou: true,
    });
  }
  if (privateOthers > 0) {
    rows.push({
      kind: "hidden-space",
      id: "private-spaces-others",
      count: privateOthers,
      toYou: false,
    });
  }
  if (impact.privateGoals?.goals) {
    rows.push({
      kind: "hidden-goal",
      id: "hidden-goals",
      count: impact.privateGoals.goals,
    });
  }
  if (impact.privateRequests?.requests) {
    rows.push({
      kind: "hidden-request",
      id: "hidden-requests",
      count: impact.privateRequests.requests,
    });
  }
  return rows;
}

export function MemberEffects({
  phone,
  viewerId,
  name,
  organization,
  impact,
  outcome,
  previewChanged,
  onClose,
  onConfirm,
  finalFocus,
}: {
  phone?: boolean;
  viewerId: string;
  name: string;
  organization: string;
  impact: RemovalImpact;
  outcome?: WriteOutcome;
  previewChanged?: boolean;
  onClose: () => void;
  /** Resolves with whether the person was removed; the dialog stays open until then. */
  onConfirm: () => Promise<boolean>;
  finalFocus: () => HTMLElement | null;
}) {
  const t = useTranslations();
  const names = {
    name: isolate(t, name),
    organization: isolate(t, organization),
  };
  const refusedWithoutPreview =
    Boolean(impact.refusal) && !hasPreviewEffects(impact);
  const summary = refusedWithoutPreview
    ? undefined
    : buildSummaryAndAlsoEnds(t, name, organization, impact);
  const passesOnRows = refusedWithoutPreview
    ? []
    : buildPassesOnRows(t, impact, viewerId);
  const showFooterNotice = Boolean(
    previewChanged ||
    (outcome && (outcome.kind !== "pending" || outcome.message)),
  );
  const hostLines =
    impact.hostLines && impact.hostLines.length > 0 ? (
      <p className={styles.effectLines}>
        {peopleText(t, impact.hostLines.join("\n"))}
      </p>
    ) : undefined;

  return (
    <ConfirmDialog
      open
      presentation={phone ? "sheet" : "dialog"}
      tone="danger"
      title={t("web.people.memberEffects.removeFrom", names)}
      description={summary?.description}
      consequences={
        <>
          {hostLines}
          <PassesOn rows={passesOnRows} alsoEnds={summary?.alsoEnds} />
        </>
      }
      notice={
        showFooterNotice ? (
          <div className={styles.removalAnswer}>
            {previewChanged && (
              <Notice tone="warning">
                {t("web.people.roleChange.previewChanged")}
              </Notice>
            )}
            <OutcomeLine outcome={outcome} />
          </div>
        ) : undefined
      }
      cancelLabel={t("web.people.memberEffects.keepName")}
      confirmLabel={t("web.people.memberEffects.removeName")}
      confirmDisabled={outcome?.kind === "unknown" || Boolean(impact.refusal)}
      confirmLoading={outcome?.kind === "pending"}
      finalFocus={finalFocus}
      onOpenChange={(open, details) => {
        if (!open && details.reason !== "action") {
          if (outcome?.kind === "pending") {
            details.cancel();
            return;
          }
          onClose();
        }
      }}
      onConfirm={async () => {
        // A rejected action keeps the dialog open.
        if (!(await onConfirm())) throw new Error("The person wasn't removed.");
      }}
    />
  );
}
