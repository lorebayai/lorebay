"use client";

import { AgentFace } from "@lorebay/ui/at-work-now";
import {
  ConfirmDialog,
  type ConfirmDialogSection,
} from "@lorebay/ui/confirm-dialog";
import { HarnessLogo } from "@lorebay/ui/harness-logo";
import { OutcomeLine, type WriteOutcome } from "@lorebay/ui/outcome-line";
import { Fragment } from "react";
import { counted, peopleText, type RemovalImpact } from "./model";
import styles from "./members.module.css";

type EffectRow = NonNullable<ConfirmDialogSection["rows"]>[number];
type AgentEffects = NonNullable<RemovalImpact["agents"]>[number];

function agentCounts({
  pursuits,
  tasks,
  plannedTasks,
  taskRequests,
}: AgentEffects) {
  return [
    pursuits && `${counted(pursuits, "pursuit")} released`,
    tasks && `${counted(tasks, "task")} canceled`,
    plannedTasks &&
      `${counted(plannedTasks, "planned task")} returned to Planned`,
    taskRequests && `${counted(taskRequests, "task request")} withdrawn`,
  ].flatMap((count) =>
    // A number stays on its noun's line.
    count ? [count.replace(" ", "\u00a0")] : [],
  );
}

function stoppedEffects(impact: RemovalImpact) {
  const rows: EffectRow[] = (impact.agents ?? []).map((effects) => {
    const { agent } = effects;
    const counts = agentCounts(effects);
    return [
      <span className={styles.effectAgent} key={agent.id}>
        <AgentFace agent={agent} size="compact" />
        <span>
          <strong>
            {peopleText(agent.name)}
            {agent.harness && (
              <>
                {" "}
                <HarnessLogo
                  harness={agent.harness}
                  namedBy={peopleText(agent.name)}
                  presentation="nested"
                />
              </>
            )}
          </strong>
          {counts.length > 0 && (
            <span className={styles.effectCounts}>
              <bdi dir="ltr">
                {counts.map((count, index) => (
                  <Fragment key={count}>
                    {index > 0 && ", "}
                    <span>{count}</span>
                  </Fragment>
                ))}
              </bdi>
            </span>
          )}
        </span>
      </span>,
      "Disconnected",
      agent.id,
    ];
  });
  if (impact.tokens)
    rows.push([counted(impact.tokens, "personal token"), "Ends"]);
  if (impact.cliSignIns)
    rows.push([counted(impact.cliSignIns, "CLI sign-in"), "Ends"]);
  if (impact.webhooks) rows.push([counted(impact.webhooks, "webhook"), "Ends"]);
  if (impact.privateTasks?.tasks)
    rows.push([
      `${counted(impact.privateTasks.tasks, "task")} in ${counted(impact.privateTasks.spaces, "private space")}`,
      "Canceled",
    ]);
  return rows;
}

export function MemberEffects({
  phone,
  name,
  organization,
  impact,
  outcome,
  onClose,
  onConfirm,
  finalFocus,
}: {
  phone?: boolean;
  name: string;
  organization: string;
  impact: RemovalImpact;
  outcome?: WriteOutcome;
  onClose: () => void;
  /** Resolves with whether the person was removed; the dialog stays open until then. */
  onConfirm: () => Promise<boolean>;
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
        sections.length === 1
          ? `${peopleText(name)} loses access to ${peopleText(organization)}, and their work stays as a former member’s.`
          : undefined
      }
      open
      presentation={phone ? "full" : "dialog"}
      layout="sectioned"
      tone="danger"
      title={`Remove ${peopleText(name)} from ${peopleText(organization)}?`}
      cancelLabel={`Keep ${peopleText(name)}`}
      confirmLabel={`Remove ${peopleText(name)}`}
      confirmDisabled={outcome?.kind === "unknown"}
      confirmLoading={outcome?.kind === "pending"}
      finalFocus={finalFocus}
      onOpenChange={(open, details) => {
        if (!open && details.reason !== "action") onClose();
      }}
      onConfirm={async () => {
        // A rejected action keeps the dialog open.
        if (!(await onConfirm())) throw new Error("The person wasn't removed.");
      }}
    >
      <OutcomeLine outcome={outcome} className={styles.removalAnswer} />
    </ConfirmDialog>
  );
}
