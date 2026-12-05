"use client";

import { AgentFace } from "@lorebay/ui/at-work-now";
import {
  ConfirmDialog,
  type ConfirmDialogSection,
} from "@lorebay/ui/confirm-dialog";
import { HarnessLogo } from "@lorebay/ui/harness-logo";
import { counted, peopleText, type RemovalImpact } from "./model";
import styles from "./members.module.css";

type EffectRow = NonNullable<ConfirmDialogSection["rows"]>[number];

function stoppedEffects(impact: RemovalImpact) {
  const rows: EffectRow[] = [];
  for (const {
    agent,
    pursuits,
    tasks,
    plannedTasks,
    taskRequests,
  } of impact.agents ?? []) {
    rows.push([
      <span className={styles.effectAgent} key={agent.id}>
        <AgentFace agent={agent} size="compact" />
        <strong>
          {peopleText(agent.name)}
          {agent.harness && (
            <HarnessLogo harness={agent.harness} presentation="nested" />
          )}
        </strong>
      </span>,
      "Disconnected",
      agent.id,
    ]);
    if (pursuits)
      rows.push([
        counted(pursuits, "pursuit"),
        "Released",
        `${agent.id}-pursuits`,
      ]);
    if (tasks)
      rows.push([counted(tasks, "task"), "Canceled", `${agent.id}-tasks`]);
    if (plannedTasks)
      rows.push([
        counted(plannedTasks, "planned task"),
        "Returns to Planned",
        `${agent.id}-planned`,
      ]);
    if (taskRequests)
      rows.push([
        counted(taskRequests, "task request"),
        "Withdrawn",
        `${agent.id}-requests`,
      ]);
  }
  if (impact.tokens)
    rows.push([counted(impact.tokens, "personal token"), "Ends"]);
  if (impact.cliSignIns)
    rows.push([counted(impact.cliSignIns, "CLI sign-in"), "Ends"]);
  if (impact.webhooks) rows.push([counted(impact.webhooks, "webhook"), "Ends"]);
  if (impact.privateTasks?.tasks)
    rows.push([
      `${counted(impact.privateTasks.tasks, "task")} in ${counted(impact.privateTasks.spaces, "private space")}`,
      "Ends",
    ]);
  return rows;
}

export function MemberEffects({
  name,
  organization,
  impact,
  failure,
  onClose,
  onConfirm,
  finalFocus,
}: {
  name: string;
  organization: string;
  impact: RemovalImpact;
  failure?: string;
  onClose: () => void;
  onConfirm: () => void;
  finalFocus: () => HTMLElement | null;
}) {
  const access = `${peopleText(name)} loses access to ${peopleText(organization)}.`;
  const stops = stoppedEffects(impact);
  const handoffs: EffectRow[] = [
    ...(impact.goals ?? []).map(({ id, name, recipient }): EffectRow => [
      `1 goal · ${peopleText(name)}`,
      peopleText(recipient),
      id,
    ]),
    ...(impact.requests ?? []).map(({ id, name, recipient }): EffectRow => [
      `1 request · ${peopleText(name)}`,
      peopleText(recipient),
      id,
    ]),
  ];
  if (impact.privateGoals?.goals) {
    const { goals, spaces } = impact.privateGoals;
    handoffs.push([
      `${counted(goals, "goal")} in ${counted(spaces, "private space")}`,
      spaces === 1 ? "Its space’s Owner" : "Their spaces’ Owners",
    ]);
  }
  if (impact.privateRequests?.requests) {
    const { requests, spaces } = impact.privateRequests;
    handoffs.push([
      `${counted(requests, "request")} in ${counted(spaces, "private space")}`,
      spaces === 1 ? "Its space’s Owner" : "Their spaces’ Owners",
    ]);
  }
  const sections: ConfirmDialogSection[] = [
    {
      heading: "Access",
      contentStyle: "plain",
      content: (
        <>
          <p>{access}</p>
          <p>Their work stays as a former member’s.</p>
        </>
      ),
    },
  ];
  if (stops.length) sections.push({ heading: "What stops", rows: stops });
  if (handoffs.length)
    sections.push({ heading: "Who takes over", rows: handoffs });
  if (impact.hostLines?.length)
    sections.push({
      heading: "Other effects",
      contentStyle: "plain",
      content: (
        <p className={styles.effectLines}>
          {peopleText(impact.hostLines.join("\n"))}
        </p>
      ),
    });
  return (
    <ConfirmDialog
      {...(sections.length > 1
        ? { variant: "counted-effects", sections }
        : { variant: "with-consequences" })}
      description={
        failure ? (
          <span className={styles.removalRefusal} role="alert">
            {failure}
          </span>
        ) : sections.length === 1 ? (
          access
        ) : undefined
      }
      open
      presentation="dialog"
      layout="sectioned"
      tone="danger"
      title={`Remove ${peopleText(name)} from ${peopleText(organization)}?`}
      cancelLabel={`Keep ${peopleText(name)}`}
      confirmLabel={`Remove ${peopleText(name)}`}
      confirmDisabled={Boolean(failure)}
      finalFocus={finalFocus}
      onOpenChange={(open, details) => {
        if (!open && details.reason !== "action") onClose();
      }}
      onConfirm={onConfirm}
    />
  );
}
