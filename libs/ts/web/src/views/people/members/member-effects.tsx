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

function workCounts(
  t: Translate,
  { pursuits, tasks, plannedTasks, taskRequests }: WorkCounts,
) {
  return [
    pursuits && t("web.people.memberEffects.pursuits", { count: pursuits }),
    tasks && t("web.people.memberEffects.tasks", { count: tasks }),
    plannedTasks &&
      t("web.people.memberEffects.plannedTasks", { count: plannedTasks }),
    taskRequests &&
      t("web.people.memberEffects.taskRequests", { count: taskRequests }),
  ].filter((count): count is string => typeof count === "string");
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
  inline = false,
) {
  const entries = [...recipients.values()].map((name) => isolate(t, name));
  const firstEntry = entries[0];
  if (!firstEntry) {
    return inline
      ? t("web.people.memberEffects.goToPrivateOwnersInline", { total })
      : t("web.people.memberEffects.goToPrivateOwners", {
          spaces: Math.max(1, privateSpaces),
        });
  }
  if (entries.length === 1 && !hasPrivateOwner) {
    return t(
      inline
        ? "web.people.memberEffects.goToOneInline"
        : "web.people.memberEffects.goToOne",
      { total, name: firstEntry },
    );
  }
  if (entries.length === 1 && hasPrivateOwner) {
    return t(
      inline
        ? "web.people.memberEffects.goToOthersInline"
        : "web.people.memberEffects.goToOthers",
      { total, name: firstEntry },
    );
  }
  return t(
    inline
      ? "web.people.memberEffects.goToPeopleInline"
      : "web.people.memberEffects.goToPeople",
    { total, count: entries.length + (hasPrivateOwner ? 1 : 0) },
  );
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
    ];
    for (const label of workCounts(t, effects)) {
      rows.push([label, "", `${agent.id}:${label}`]);
    }
    sections.push({
      id: `agent:${agent.id}`,
      heading: peopleText(t, agent.name),
      rows,
    });
  }

  if (impact.privateTasks) {
    const { spaces, tasks, plannedTasks, taskRequests, pursuits } =
      impact.privateTasks;
    const counts = workCounts(t, impact.privateTasks);
    if (counts.length > 0) {
      sections.push({
        id: "private-tasks",
        heading: t("web.people.memberEffects.inPrivateSpaces", { spaces }),
        rows: counts.map((label) => [
          label,
          tasks && !plannedTasks && !taskRequests && !pursuits
            ? t("web.people.memberEffects.canceled")
            : "",
          `private:${label}`,
        ]),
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
      t("web.people.memberEffects.ends"),
      "tokens",
    ]);
  }
  if (impact.cliSignIns) {
    personRows.push([
      t("web.people.memberEffects.cliSignIns", { count: impact.cliSignIns }),
      t("web.people.memberEffects.ends"),
      "cli",
    ]);
  }
  if (impact.webhooks) {
    personRows.push([
      t("web.people.memberEffects.webhooks", { count: impact.webhooks }),
      t("web.people.memberEffects.ends"),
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
  const totals = summarizeTotals(t, impact);
  const recipients = totals.recipientNames;
  const baseAccess =
    impact.access !== undefined
      ? peopleText(t, impact.access)
      : totals.agents.length === 1 && totals.agents[0]
        ? t("web.people.memberEffects.losesAccessWithAgent", {
            ...names,
            agent: isolate(t, totals.agents[0].agent.name),
          })
        : totals.agents.length > 1
          ? t("web.people.memberEffects.losesAccessWithAgents", {
              ...names,
              count: totals.agents.length,
            })
          : t("web.people.memberEffects.losesAccess", names);

  const canceledParts = [
    totals.tasksCanceled > 0 &&
      t("web.people.memberEffects.canceledSummary", {
        count: totals.tasksCanceled,
      }),
    totals.withdrawnTotal > 0 &&
      t("web.people.memberEffects.withdrawnCount", {
        count: totals.withdrawnTotal,
      }),
  ].filter((part): part is string => typeof part === "string");

  const signInParts = [
    totals.tokens > 0 &&
      t("web.people.memberEffects.personalTokensShort", {
        count: totals.tokens,
      }),
    totals.cliSignIns > 0 &&
      t("web.people.memberEffects.cliSignInsShort", {
        count: totals.cliSignIns,
      }),
    totals.webhooks > 0 &&
      t("web.people.memberEffects.webhooksShort", { count: totals.webhooks }),
  ].filter((part): part is string => typeof part === "string");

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
    canceledParts.length > 0
      ? [
          format.list(canceledParts, "comma"),
          t("web.people.memberEffects.canceled"),
          "canceled-work",
        ]
      : signInParts.length > 0
        ? [
            format.list(signInParts, "comma"),
            t("web.people.memberEffects.ends"),
            "ending-access",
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
  const facts = phone ? phoneFacts : desktopFacts;

  const extraSentences: string[] = [];
  if (
    phone ||
    (totals.tasksCanceled > 0 && (!lossRow || !desktopFacts.includes(lossRow)))
  ) {
    if (totals.tasksCanceled > 0) {
      extraSentences.push(
        t("web.people.memberEffects.phoneCanceledTasks", {
          count: totals.tasksCanceled,
        }),
      );
    }
    if (totals.withdrawnTotal > 0) {
      extraSentences.push(
        t("web.people.memberEffects.phoneWithdrawn", {
          count: totals.withdrawnTotal,
        }),
      );
    }
  }
  if (phone || (signInParts.length > 0 && lossRow?.[2] !== "ending-access")) {
    if (signInParts.length === 1 && signInParts[0]) {
      extraSentences.push(
        t("web.people.memberEffects.phoneSignInEnds", {
          item: signInParts[0],
        }),
      );
    } else if (signInParts.length > 1) {
      extraSentences.push(
        t("web.people.memberEffects.phoneSignInsEnd", {
          items: format.list(signInParts, "and"),
        }),
      );
    }
  }
  if (totals.pursuitsReleased > 0) {
    extraSentences.push(
      t("web.people.memberEffects.phonePursuits", {
        count: totals.pursuitsReleased,
      }),
    );
  }
  if (totals.plannedReturned > 0) {
    extraSentences.push(
      t("web.people.memberEffects.phonePlanned", {
        count: totals.plannedReturned,
      }),
    );
  }
  if (phone && handoffTotal > 0) {
    const items = t("web.people.memberEffects.handoffCounts", {
      goals: totals.assignedGoals,
      requests: totals.assignedRequests,
    });
    const to = recipientLabel(
      t,
      handoffTotal,
      recipients,
      totals.hasPrivateOwner,
      Math.max(
        impact.privateGoals?.spaces ?? 0,
        impact.privateRequests?.spaces ?? 0,
      ),
      true,
    );
    extraSentences.push(
      t(
        handoffTotal === 1
          ? "web.people.memberEffects.phoneHandoffOne"
          : "web.people.memberEffects.phoneHandoff",
        { items, recipient: to },
      ),
    );
  }

  const description = extraSentences.length
    ? `${baseAccess} ${extraSentences.join(" ")}`
    : baseAccess;

  const details = buildDetailSections(t, format, name, impact, viewerId);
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
    >
      {showFooterNotice && (
        <div className={styles.removalAnswer}>
          {previewChanged && (
            <Notice tone="warning">
              {t("web.people.roleChange.previewChanged")}
            </Notice>
          )}
          <OutcomeLine outcome={outcome} />
        </div>
      )}
    </ConfirmDialog>
  );
}
