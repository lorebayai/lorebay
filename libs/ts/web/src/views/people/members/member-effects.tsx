"use client";

import { useTranslations } from "#translator";
import { AgentFace } from "@lorebay/ui/at-work-now";
import {
  ConfirmDialog,
  type ConfirmDialogRow,
  type ConfirmDialogSection,
} from "@lorebay/ui/confirm-dialog";
import { HarnessLogo } from "@lorebay/ui/harness-logo";
import { Notice } from "@lorebay/ui/notice";
import { OutcomeLine, type WriteOutcome } from "@lorebay/ui/outcome-line";
import { useFormats, type Formats } from "@lorebay/ui/format";
import type { Translate } from "@lorebay/ui/messages";
import { peopleText, type RemovalImpact } from "./model";
import styles from "./members.module.css";

const isolate = (t: Translate, value: string) =>
  `\u2068${peopleText(t, value)}\u2069`;

type WorkCounts = Pick<
  NonNullable<RemovalImpact["agents"]>[number],
  "pursuits" | "tasks" | "plannedTasks" | "taskRequests"
>;

function splitWorkRows(
  t: Translate,
  keyPrefix: string,
  { pursuits, tasks, plannedTasks, taskRequests }: WorkCounts,
): ConfirmDialogRow[] {
  const rows: ConfirmDialogRow[] = [];
  if (tasks) {
    rows.push([
      t("web.people.memberEffects.tasksCount", { count: tasks }),
      t("web.people.memberEffects.canceled"),
      `${keyPrefix}:tasks`,
    ]);
  }
  if (plannedTasks) {
    rows.push([
      t("web.people.memberEffects.plannedTasksCount", { count: plannedTasks }),
      t("web.people.memberEffects.freeForOthers"),
      `${keyPrefix}:planned`,
    ]);
  }
  if (pursuits) {
    rows.push([
      t("web.people.memberEffects.pursuitsCount", { count: pursuits }),
      t("web.people.memberEffects.freeForOthers"),
      `${keyPrefix}:pursuits`,
    ]);
  }
  if (taskRequests) {
    rows.push([
      t("web.people.memberEffects.taskRequestsCount", { count: taskRequests }),
      t("web.people.memberEffects.withdrawn"),
      `${keyPrefix}:requests`,
    ]);
  }
  return rows;
}

function ownerLines(
  t: Translate,
  format: Formats,
  impact: RemovalImpact,
  viewerId: string,
) {
  type Owners = NonNullable<RemovalImpact["spaceOwners"]>[number]["owners"];
  const groups = new Map<string, { spaces: string[]; owners: Owners }>();
  for (const { name, owners } of impact.spaceOwners ?? []) {
    if (!owners.length) continue;
    const key = JSON.stringify(owners.map(({ id }) => id).sort());
    const group = groups.get(key) ?? { spaces: [], owners };
    group.spaces.push(isolate(t, name));
    groups.set(key, group);
  }
  const lines = [...groups].map(([key, group]) => {
    const spaces = format.list(group.spaces, "and");
    const others = group.owners.filter(({ id }) => id !== viewerId);
    const names = format.list(
      others.map(({ name }) => isolate(t, name)),
      "and",
    );
    const yours = others.length < group.owners.length;
    const sentence = yours
      ? others.length
        ? t("web.people.memberEffects.youCoOwn", { spaces, names })
        : t("web.people.memberEffects.youOwn", { spaces })
      : others.length === 1
        ? t("web.people.memberEffects.personOwns", { spaces, name: names })
        : t("web.people.memberEffects.peopleOwn", { spaces, names });
    return <p key={key}>{sentence}</p>;
  });
  const { spaces = 0, yours = 0 } = impact.privateSpaceOwners ?? {};
  const privateLines = [
    ["private-yours", yours, "web.people.memberEffects.youOwnPrivate"],
    [
      "private-others",
      spaces - yours,
      "web.people.memberEffects.privateNewOwners",
    ],
  ] as const;
  for (const [key, count, message] of privateLines) {
    if (count > 0) lines.push(<p key={key}>{t(message, { count })}</p>);
  }
  return lines;
}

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

function summarizeTotals(t: Translate, impact: RemovalImpact) {
  const agents = impact.agents ?? [];
  let tasksCanceled = impact.privateTasks?.tasks ?? 0;
  let plannedReturned = impact.privateTasks?.plannedTasks ?? 0;
  let pursuitsReleased = impact.privateTasks?.pursuits ?? 0;
  let taskRequestsWithdrawn = impact.privateTasks?.taskRequests ?? 0;
  for (const agent of agents) {
    tasksCanceled += agent.tasks ?? 0;
    plannedReturned += agent.plannedTasks ?? 0;
    pursuitsReleased += agent.pursuits ?? 0;
    taskRequestsWithdrawn += agent.taskRequests ?? 0;
  }
  const withdrawnTotal =
    taskRequestsWithdrawn +
    (impact.withdrawnRequests ?? []).reduce((sum, item) => sum + item.count, 0);

  let assignedGoals = impact.privateGoals?.goals ?? 0;
  let assignedRequests = impact.privateRequests?.requests ?? 0;
  let unassignedRequests = impact.privateRequests?.unassigned ?? 0;
  const recipientNames = new Map<string, string>();
  const hasPrivateOwner =
    Boolean(impact.privateGoals?.goals) ||
    Boolean(impact.privateRequests?.requests);
  for (const goal of impact.goals ?? []) {
    assignedGoals += 1;
    const key = goal.recipientId ?? `name:${goal.recipient}`;
    recipientNames.set(key, peopleText(t, goal.recipient));
  }
  for (const req of impact.requests ?? []) {
    const count = req.count ?? 1;
    if (req.recipient === null) {
      unassignedRequests += count;
    } else {
      assignedRequests += count;
      const key = req.recipientId ?? `name:${req.recipient}`;
      recipientNames.set(key, peopleText(t, req.recipient));
    }
  }
  return {
    agents,
    tasksCanceled,
    plannedReturned,
    pursuitsReleased,
    withdrawnTotal,
    assignedGoals,
    assignedRequests,
    unassignedRequests,
    recipientNames,
    hasPrivateOwner,
    tokens: impact.tokens ?? 0,
    cliSignIns: impact.cliSignIns ?? 0,
    webhooks: impact.webhooks ?? 0,
  };
}

function recipientLabel(
  t: Translate,
  total: number,
  recipients: Map<string, string>,
  hasPrivateOwner: boolean,
  privateSpaces: number,
) {
  const entries = [...recipients.values()].map((name) => isolate(t, name));
  const firstEntry = entries[0];
  if (!firstEntry) {
    return t("web.people.memberEffects.goToPrivateOwners", {
      spaces: Math.max(1, privateSpaces),
    });
  }
  if (entries.length === 1 && !hasPrivateOwner) {
    return t("web.people.memberEffects.goToOne", { total, name: firstEntry });
  }
  if (entries.length === 1 && hasPrivateOwner) {
    return t("web.people.memberEffects.goToOthersNamed", {
      total,
      name: firstEntry,
    });
  }
  if (hasPrivateOwner) {
    return t("web.people.memberEffects.goToOthers", { total });
  }
  return t("web.people.memberEffects.goToPeople", {
    total,
    count: entries.length,
  });
}

function handoffSentence(
  t: Translate,
  goals: number,
  requests: number,
  recipients: Map<string, string>,
  hasPrivateOwner: boolean,
) {
  const entries = [...recipients.values()].map((name) => isolate(t, name));
  const firstEntry = entries[0];
  if (!firstEntry) {
    return t("web.people.memberEffects.summaryHandoffToPrivateOwners", {
      goals,
      requests,
    });
  }
  if (entries.length === 1 && !hasPrivateOwner) {
    return t("web.people.memberEffects.summaryHandoffToOne", {
      goals,
      requests,
      name: firstEntry,
    });
  }
  if (entries.length === 1 && hasPrivateOwner) {
    return t("web.people.memberEffects.summaryHandoffToOthersNamed", {
      goals,
      requests,
      name: firstEntry,
    });
  }
  if (hasPrivateOwner) {
    return t("web.people.memberEffects.summaryHandoffToOthers", {
      goals,
      requests,
    });
  }
  return t("web.people.memberEffects.summaryHandoffToPeople", {
    goals,
    requests,
    count: entries.length,
  });
}

function buildDetailSections(
  t: Translate,
  format: Formats,
  name: string,
  impact: RemovalImpact,
  viewerId: string,
): ConfirmDialogSection[] {
  const sections: ConfirmDialogSection[] = [];
  for (const effects of impact.agents ?? []) {
    const { agent } = effects;
    const rows: ConfirmDialogRow[] = [
      [
        <span className={styles.effectAgent} key={agent.id}>
          <AgentFace agent={agent} size="compact" />
          <strong>
            <bdi>{peopleText(t, agent.name)}</bdi>
            {agent.harness && (
              <>
                {" "}
                <HarnessLogo
                  harness={agent.harness}
                  namedBy={peopleText(t, agent.name)}
                  presentation="nested"
                />
              </>
            )}
          </strong>
        </span>,
        t("web.people.memberEffects.disconnected"),
        `disc:${agent.id}`,
      ],
      ...splitWorkRows(t, agent.id, effects),
    ];
    sections.push({
      id: `agent:${agent.id}`,
      heading: peopleText(t, agent.name),
      rows,
    });
  }

  if (impact.privateTasks) {
    const rows = splitWorkRows(t, "private", impact.privateTasks);
    if (rows.length > 0) {
      sections.push({
        id: "private-tasks",
        heading: t("web.people.memberEffects.inPrivateSpaces", {
          spaces: impact.privateTasks.spaces,
        }),
        rows,
      });
    }
  }

  const byRecipient = new Map<
    string,
    { label: string; rows: ConfirmDialogRow[] }
  >();
  for (const goal of impact.goals ?? []) {
    const key = goal.recipientId ?? `name:${goal.recipient}`;
    const entry = byRecipient.get(key) ?? {
      label: t("web.people.memberEffects.goesToHeading", {
        name: isolate(t, goal.recipient),
      }),
      rows: [],
    };
    entry.rows.push([
      t("web.people.memberEffects.goal", { name: isolate(t, goal.name) }),
      <bdi>{peopleText(t, goal.recipient)}</bdi>,
      `goal:${goal.id}`,
    ]);
    byRecipient.set(key, entry);
  }
  const unassignedRows: ConfirmDialogRow[] = [];
  for (const req of impact.requests ?? []) {
    const label =
      req.count === undefined
        ? t("web.people.memberEffects.request", { name: isolate(t, req.name) })
        : t("web.people.memberEffects.requestsInSpace", {
            count: req.count,
            space: isolate(t, req.name),
          });
    if (req.recipient === null) {
      unassignedRows.push([
        label,
        t("web.people.memberEffects.waitingOnNobody"),
        `req:${req.id}`,
      ]);
      continue;
    }
    const key = req.recipientId ?? `name:${req.recipient}`;
    const entry = byRecipient.get(key) ?? {
      label: t("web.people.memberEffects.goesToHeading", {
        name: isolate(t, req.recipient),
      }),
      rows: [],
    };
    entry.rows.push([
      label,
      <bdi>{peopleText(t, req.recipient)}</bdi>,
      `req:${req.id}`,
    ]);
    byRecipient.set(key, entry);
  }
  for (const [key, entry] of byRecipient) {
    sections.push({
      id: `recipient:${key}`,
      heading: entry.label,
      rows: entry.rows,
    });
  }

  const privateHandoffs: ConfirmDialogRow[] = [];
  if (impact.privateGoals?.goals) {
    const { goals, spaces } = impact.privateGoals;
    privateHandoffs.push([
      t("web.people.memberEffects.privateGoals", { count: goals, spaces }),
      t("web.people.memberEffects.goToPrivateOwners", { spaces }),
      "private-goals",
    ]);
  }
  if (impact.privateRequests?.requests) {
    const { requests, spaces } = impact.privateRequests;
    privateHandoffs.push([
      t("web.people.memberEffects.privateRequests", {
        count: requests,
        spaces,
      }),
      t("web.people.memberEffects.goToPrivateOwners", { spaces }),
      "private-requests",
    ]);
  }
  if (impact.privateRequests?.unassigned) {
    unassignedRows.push([
      t("web.people.memberEffects.privateRequestsUnassigned", {
        count: impact.privateRequests.unassigned,
      }),
      t("web.people.memberEffects.waitingOnNobody"),
      "private-requests-unassigned",
    ]);
  }
  if (unassignedRows.length > 0) {
    sections.push({
      id: "unassigned",
      heading: t("web.people.memberEffects.waitingOnNobody"),
      rows: unassignedRows,
    });
  }
  if (privateHandoffs.length > 0) {
    sections.push({
      id: "private-handoffs",
      heading: t("web.people.memberEffects.whoTakesOver"),
      rows: privateHandoffs,
    });
  }

  const ownership = ownerLines(t, format, impact, viewerId);
  if (ownership.length > 0) {
    sections.push({
      id: "ownership",
      heading: t("web.people.memberEffects.whoTakesOver"),
      contentStyle: "plain",
      content: ownership,
    });
  }

  const personRows: ConfirmDialogRow[] = [
    [
      t("web.people.memberEffects.whatNameMade", { name: isolate(t, name) }),
      t("web.people.memberEffects.stays"),
      "work-stays",
    ],
  ];
  for (const { id, spaceName, count } of impact.withdrawnRequests ?? []) {
    if (!count) continue;
    personRows.push([
      spaceName
        ? t("web.people.memberEffects.requestsInSpace", {
            count,
            space: isolate(t, spaceName),
          })
        : t("web.people.memberEffects.withdrawnRequestsOutside", { count }),
      t("web.people.memberEffects.withdrawn"),
      `withdrawn:${id}`,
    ]);
  }
  if (impact.tokens) {
    personRows.push([
      t("web.people.memberEffects.tokens", { count: impact.tokens }),
      t("web.people.memberEffects.endsPlural", { count: impact.tokens }),
      "tokens",
    ]);
  }
  if (impact.cliSignIns) {
    personRows.push([
      t("web.people.memberEffects.cliSignIns", { count: impact.cliSignIns }),
      t("web.people.memberEffects.endsPlural", { count: impact.cliSignIns }),
      "cli",
    ]);
  }
  if (impact.webhooks) {
    personRows.push([
      t("web.people.memberEffects.webhooks", { count: impact.webhooks }),
      t("web.people.memberEffects.endsPlural", { count: impact.webhooks }),
      "webhooks",
    ]);
  }
  if (sections.length > 0 || personRows.length > 1) {
    sections.push({
      id: "person",
      heading: peopleText(t, name),
      rows: personRows,
    });
  }
  return sections;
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
  const format = useFormats();
  const names = {
    name: isolate(t, name),
    organization: isolate(t, organization),
  };
  const refusedWithoutPreview =
    Boolean(impact.refusal) && !hasPreviewEffects(impact);
  const totals = summarizeTotals(t, impact);
  const recipients = totals.recipientNames;

  const singleAgent = totals.agents.length === 1 ? totals.agents[0] : undefined;
  const agentRow: ConfirmDialogRow | undefined = singleAgent
    ? [
        <span className={styles.effectAgent} key={singleAgent.agent.id}>
          <AgentFace agent={singleAgent.agent} size="compact" />
          <strong>
            <bdi>{peopleText(t, singleAgent.agent.name)}</bdi>
          </strong>
        </span>,
        t("web.people.memberEffects.disconnected"),
        `agent:${singleAgent.agent.id}`,
      ]
    : totals.agents.length > 1
      ? [
          t("web.people.memberEffects.agentsDisconnected", {
            count: totals.agents.length,
          }),
          t("web.people.memberEffects.disconnected"),
          "agents-disconnected",
        ]
      : undefined;

  const lossRow: ConfirmDialogRow | undefined =
    totals.tasksCanceled > 0 && totals.withdrawnTotal > 0
      ? [
          t("web.people.memberEffects.canceledAndWithdrawnRow", {
            tasks: totals.tasksCanceled,
            requests: totals.withdrawnTotal,
          }),
          t("web.people.memberEffects.lostWorkLabel"),
          "lost-work",
        ]
      : totals.tasksCanceled > 0
        ? [
            t("web.people.memberEffects.canceledSummary", {
              count: totals.tasksCanceled,
            }),
            t("web.people.memberEffects.canceled"),
            "canceled-work",
          ]
        : totals.withdrawnTotal > 0
          ? [
              t("web.people.memberEffects.withdrawnCount", {
                count: totals.withdrawnTotal,
              }),
              t("web.people.memberEffects.withdrawn"),
              "withdrawn-work",
            ]
          : undefined;

  const unassignedRow: ConfirmDialogRow | undefined =
    totals.unassignedRequests > 0
      ? [
          t("web.people.memberEffects.unassignedRequestsCount", {
            count: totals.unassignedRequests,
          }),
          t("web.people.memberEffects.waitingOnNobody"),
          "unassigned-requests",
        ]
      : undefined;

  const ownerGroups = impact.spaceOwners ?? [];
  const privateOwners = impact.privateSpaceOwners?.spaces ?? 0;
  const totalNewOwnerSpaces = ownerGroups.length + privateOwners;
  const singleSpaceOwner =
    ownerGroups.length === 1 && privateOwners === 0
      ? ownerGroups[0]
      : undefined;
  const ownerRow: ConfirmDialogRow | undefined = singleSpaceOwner
    ? [
        peopleText(t, singleSpaceOwner.name),
        singleSpaceOwner.owners.some(({ id }) => id === viewerId) &&
        singleSpaceOwner.owners.length === 1
          ? t("web.people.memberEffects.newOwnerYou")
          : singleSpaceOwner.owners.length === 1 && singleSpaceOwner.owners[0]
            ? t("web.people.memberEffects.newOwnerPerson", {
                name: isolate(t, singleSpaceOwner.owners[0].name),
              })
            : t("web.people.memberEffects.newOwnerPeople", {
                names: format.list(
                  singleSpaceOwner.owners.map(({ name }) => isolate(t, name)),
                  "and",
                ),
              }),
        `owner:${singleSpaceOwner.id}`,
      ]
    : totalNewOwnerSpaces > 0
      ? [
          t("web.people.memberEffects.newOwnersCount", {
            count: totalNewOwnerSpaces,
          }),
          t("web.people.memberEffects.newOwnersValue"),
          "new-owners",
        ]
      : undefined;

  const handoffTotal = totals.assignedGoals + totals.assignedRequests;
  const handoffRow: ConfirmDialogRow | undefined =
    handoffTotal > 0
      ? [
          t("web.people.memberEffects.handoffCounts", {
            goals: totals.assignedGoals,
            requests: totals.assignedRequests,
          }),
          recipientLabel(
            t,
            handoffTotal,
            recipients,
            totals.hasPrivateOwner,
            Math.max(
              impact.privateGoals?.spaces ?? 0,
              impact.privateRequests?.spaces ?? 0,
            ),
          ),
          "handoffs",
        ]
      : undefined;

  const candidateRows = [
    ...(ownerRow ? [ownerRow] : []),
    ...(unassignedRow ? [unassignedRow] : []),
    ...(lossRow ? [lossRow] : []),
    ...(handoffRow ? [handoffRow] : []),
    ...(agentRow ? [agentRow] : []),
  ];
  const desktopFacts = candidateRows.slice(0, 3);
  const phoneFacts = [
    ...(ownerRow ? [ownerRow] : []),
    ...(unassignedRow ? [unassignedRow] : []),
  ];
  const facts = refusedWithoutPreview ? [] : phone ? phoneFacts : desktopFacts;

  const baseAccess = refusedWithoutPreview
    ? undefined
    : impact.access !== undefined
      ? peopleText(t, impact.access)
      : totals.agents.length === 1 && singleAgent
        ? t("web.people.memberEffects.losesAccessWithAgent", {
            ...names,
            agent: isolate(t, singleAgent.agent.name),
          })
        : totals.agents.length > 1
          ? t("web.people.memberEffects.losesAccessWithAgents", {
              ...names,
              count: totals.agents.length,
            })
          : t("web.people.memberEffects.losesAccess", names);

  const summaryParts: string[] = [];
  if (baseAccess) summaryParts.push(baseAccess);
  const agentRowVisible = Boolean(agentRow && facts.includes(agentRow));
  const agentAlreadyNamed =
    impact.access === undefined && totals.agents.length > 0;
  if (
    !refusedWithoutPreview &&
    totals.agents.length > 0 &&
    !agentRowVisible &&
    !agentAlreadyNamed
  ) {
    summaryParts.push(
      singleAgent
        ? t("web.people.memberEffects.agentLosesAccessToo", {
            agent: isolate(t, singleAgent.agent.name),
          })
        : t("web.people.memberEffects.agentsLoseAccessToo", {
            count: totals.agents.length,
          }),
    );
  }
  const lossRowVisible = Boolean(lossRow && facts.includes(lossRow));
  if (!refusedWithoutPreview && !lossRowVisible) {
    if (totals.tasksCanceled > 0 && totals.withdrawnTotal > 0) {
      summaryParts.push(
        t("web.people.memberEffects.summaryTasksAndRequestsLost", {
          tasks: totals.tasksCanceled,
          requests: totals.withdrawnTotal,
        }),
      );
    } else if (totals.tasksCanceled > 0) {
      summaryParts.push(
        t("web.people.memberEffects.summaryTasksCanceled", {
          count: totals.tasksCanceled,
        }),
      );
    } else if (totals.withdrawnTotal > 0) {
      summaryParts.push(
        t("web.people.memberEffects.summaryRequestsWithdrawn", {
          count: totals.withdrawnTotal,
        }),
      );
    }
  }
  const handoffRowVisible = Boolean(handoffRow && facts.includes(handoffRow));
  if (!refusedWithoutPreview && handoffTotal > 0 && !handoffRowVisible) {
    summaryParts.push(
      handoffSentence(
        t,
        totals.assignedGoals,
        totals.assignedRequests,
        recipients,
        totals.hasPrivateOwner,
      ),
    );
  }

  const description =
    summaryParts.length > 0 ? summaryParts.join(" ") : undefined;
  const details = refusedWithoutPreview
    ? []
    : buildDetailSections(t, format, name, impact, viewerId);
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
      description={description}
      facts={facts}
      details={details}
      consequences={hostLines}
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
