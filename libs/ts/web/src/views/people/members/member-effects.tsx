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
import { firstName } from "@lorebay/ui/role-picker";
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

function displayNameResolver(t: Translate, impact: RemovalImpact) {
  const nameIds = new Map<string, Set<string>>();
  const track = (name: string, id: string | null | undefined) => {
    if (!id) return;
    const ids = nameIds.get(name) ?? new Set<string>();
    ids.add(id);
    nameIds.set(name, ids);
  };
  for (const space of impact.spaceOwners ?? []) {
    for (const owner of space.owners) track(owner.name, owner.id);
  }
  for (const goal of impact.goals ?? []) {
    track(goal.recipient, goal.recipientId);
  }
  for (const req of impact.requests ?? []) {
    if (req.recipient !== null) track(req.recipient, req.recipientId);
  }
  return (name: string, username?: string) => {
    const base = peopleText(t, name);
    const collides = (nameIds.get(name)?.size ?? 0) > 1;
    return collides && username ? `${base} (@${username})` : base;
  };
}

function ownerLines(
  t: Translate,
  format: Formats,
  impact: RemovalImpact,
  viewerId: string,
  resolveName: (name: string, username?: string) => string,
) {
  type Owners = NonNullable<RemovalImpact["spaceOwners"]>[number]["owners"];
  const groups = new Map<
    string,
    { spaces: string[]; owners: Owners; gainingIds: Set<string> }
  >();
  for (const {
    name,
    owners,
    private: isPrivate,
    gainingOwnerIds,
  } of impact.spaceOwners ?? []) {
    if (!owners.length) continue;
    const gaining = isPrivate ? (gainingOwnerIds ?? []).toSorted() : [];
    const key = JSON.stringify([owners.map(({ id }) => id).sort(), gaining]);
    const group = groups.get(key) ?? {
      spaces: [],
      owners,
      gainingIds: new Set(gaining),
    };
    group.spaces.push(isolate(t, name));
    groups.set(key, group);
  }
  const lines = [...groups].map(([key, group]) => {
    const spaces = format.list(group.spaces, "and");
    const others = group.owners.filter(({ id }) => id !== viewerId);
    const names = format.list(
      others.map(({ id, name, username }) => {
        const label = `\u2068${resolveName(name, username)}\u2069`;
        return group.gainingIds.has(id)
          ? t("web.people.memberEffects.gainsReadAccess", { name: label })
          : label;
      }),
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

function summarizeTotals(
  impact: RemovalImpact,
  resolveName: (name: string, username?: string) => string,
) {
  const agents = impact.agents ?? [];
  let tasksCanceled = impact.privateTasks?.tasks ?? 0;
  let taskRequestsWithdrawn = impact.privateTasks?.taskRequests ?? 0;
  for (const agent of agents) {
    tasksCanceled += agent.tasks ?? 0;
    taskRequestsWithdrawn += agent.taskRequests ?? 0;
  }
  const withdrawnTotal =
    taskRequestsWithdrawn +
    (impact.withdrawnRequests ?? []).reduce((sum, item) => sum + item.count, 0);

  let assignedGoals = impact.privateGoals?.goals ?? 0;
  let assignedRequests = impact.privateRequests?.requests ?? 0;
  let unassignedRequests = impact.privateRequests?.unassigned ?? 0;
  const privateHandoffCount =
    (impact.privateGoals?.goals ?? 0) + (impact.privateRequests?.requests ?? 0);
  const recipientNames = new Map<string, string>();
  for (const goal of impact.goals ?? []) {
    assignedGoals += 1;
    const key = goal.recipientId ?? `name:${goal.recipient}`;
    recipientNames.set(
      key,
      resolveName(goal.recipient, goal.recipientUsername),
    );
  }
  for (const req of impact.requests ?? []) {
    const count = req.count ?? 1;
    if (req.recipient === null) {
      unassignedRequests += count;
    } else {
      assignedRequests += count;
      const key = req.recipientId ?? `name:${req.recipient}`;
      recipientNames.set(
        key,
        resolveName(req.recipient, req.recipientUsername),
      );
    }
  }
  return {
    agents,
    tasksCanceled,
    withdrawnTotal,
    assignedGoals,
    assignedRequests,
    unassignedRequests,
    privateHandoffCount,
    recipientNames,
    hasPrivateOwner: privateHandoffCount > 0,
  };
}

function recipientLabel(
  t: Translate,
  total: number,
  recipients: Map<string, string>,
  privateCount: number,
) {
  const entries = [...recipients.values()].map((name) => `\u2068${name}\u2069`);
  const firstEntry = entries[0];
  if (!firstEntry) {
    return t("web.people.memberEffects.goToDeciders", { total });
  }
  if (privateCount > 0) {
    return entries.length === 1
      ? t("web.people.memberEffects.goToWithPrivate", {
          name: firstEntry,
          count: privateCount,
        })
      : t("web.people.memberEffects.goToPeopleWithPrivate", {
          count: entries.length,
          private: privateCount,
        });
  }
  if (entries.length === 1) {
    return t("web.people.memberEffects.goToOne", { total, name: firstEntry });
  }
  return t("web.people.memberEffects.goToPeople", {
    total,
    count: entries.length,
  });
}

function collectGainingReaders(impact: RemovalImpact) {
  const byId = new Map<
    string,
    { id: string; name: string; username?: string; spaces: Set<string> }
  >();
  let gainingSpaceCount = 0;
  for (const space of impact.spaceOwners ?? []) {
    if (!space.private || !space.gainingOwnerIds?.length) continue;
    gainingSpaceCount += 1;
    const gainingSet = new Set(space.gainingOwnerIds);
    for (const owner of space.owners) {
      if (!gainingSet.has(owner.id)) continue;
      const entry = byId.get(owner.id) ?? {
        id: owner.id,
        name: owner.name,
        username: owner.username,
        spaces: new Set<string>(),
      };
      entry.spaces.add(space.name);
      byId.set(owner.id, entry);
    }
  }
  const readers = [...byId.values()];
  const nonGainingVisible =
    (impact.spaceOwners?.length ?? 0) - gainingSpaceCount;
  return { readers, gainingSpaceCount, nonGainingVisible };
}

function phoneTargetLabel(t: Translate, recipients: Map<string, string>) {
  const entries = [...recipients.values()].map((name) => `\u2068${name}\u2069`);
  const firstEntry = entries[0];
  if (!firstEntry) {
    return t("web.people.memberEffects.phoneTargetDeciders");
  }
  if (entries.length === 1) return firstEntry;
  return t("web.people.memberEffects.phoneTargetPeople", {
    count: entries.length,
  });
}

function phoneHandoffSentence(
  t: Translate,
  impact: RemovalImpact,
  recipients: Map<string, string>,
) {
  const visibleGoals = impact.goals ?? [];
  const visibleRequests = (impact.requests ?? []).filter(
    (req) => req.recipient !== null,
  );
  const visibleRequestCount = visibleRequests.reduce(
    (sum, req) => sum + (req.count ?? 1),
    0,
  );
  const privateGoals = impact.privateGoals?.goals ?? 0;
  const privateRequests = impact.privateRequests?.requests ?? 0;
  const parts: string[] = [];
  if (visibleGoals.length === 1 && visibleGoals[0]) {
    const goal = isolate(t, visibleGoals[0].name);
    const target = phoneTargetLabel(t, recipients);
    parts.push(
      visibleRequestCount > 0
        ? t("web.people.memberEffects.phoneGoalAndRequests", {
            goal,
            count: visibleRequestCount,
            target,
          })
        : t("web.people.memberEffects.phoneGoalAndPrivate", {
            goal,
            target,
          }),
    );
  } else if (visibleGoals.length + visibleRequestCount > 0) {
    parts.push(
      t("web.people.memberEffects.phoneOutcomeHandoff", {
        goals: visibleGoals.length,
        requests: visibleRequestCount,
        target: phoneTargetLabel(t, recipients),
      }),
    );
  }
  if (privateGoals > 0) {
    parts.push(
      t("web.people.memberEffects.phonePrivateGoals", { count: privateGoals }),
    );
  }
  if (privateRequests > 0) {
    parts.push(
      t("web.people.memberEffects.phonePrivateRequests", {
        count: privateRequests,
      }),
    );
  }
  return parts.join(" ");
}

function phoneOutcomeSentence(
  t: Translate,
  impact: RemovalImpact,
  tasks: number,
  requestsWithdrawn: number,
  recipients: Map<string, string>,
) {
  const handoff = phoneHandoffSentence(t, impact, recipients);
  if (tasks > 0 && requestsWithdrawn > 0 && handoff) {
    return t("web.people.memberEffects.phoneOutcomeBothAndHandoff", {
      tasks,
      requests: requestsWithdrawn,
      handoff,
    });
  }
  if (tasks > 0 && requestsWithdrawn > 0) {
    return t("web.people.memberEffects.phoneOutcomeBoth", {
      tasks,
      requests: requestsWithdrawn,
    });
  }
  if (tasks > 0 && handoff) {
    return t("web.people.memberEffects.phoneOutcomeTasksAndHandoff", {
      count: tasks,
      handoff,
    });
  }
  if (requestsWithdrawn > 0 && handoff) {
    return t("web.people.memberEffects.phoneOutcomeRequestsAndHandoff", {
      count: requestsWithdrawn,
      handoff,
    });
  }
  if (tasks > 0) {
    return t("web.people.memberEffects.phoneOutcomeTasks", { count: tasks });
  }
  if (requestsWithdrawn > 0) {
    return t("web.people.memberEffects.phoneOutcomeRequests", {
      count: requestsWithdrawn,
    });
  }
  return handoff || undefined;
}

function buildDetailSections(
  t: Translate,
  format: Formats,
  name: string,
  impact: RemovalImpact,
  viewerId: string,
  resolveName: (name: string, username?: string) => string,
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

  const byRecipient = new Map<string, { label: string; lines: string[] }>();
  for (const goal of impact.goals ?? []) {
    const key = goal.recipientId ?? `name:${goal.recipient}`;
    const display = resolveName(goal.recipient, goal.recipientUsername);
    const entry = byRecipient.get(key) ?? {
      label: t("web.people.memberEffects.goesToHeading", {
        name: `\u2068${display}\u2069`,
      }),
      lines: [],
    };
    entry.lines.push(
      goal.spaceName
        ? t("web.people.memberEffects.goalTitleSpace", {
            name: isolate(t, goal.name),
            space: isolate(t, goal.spaceName),
          })
        : isolate(t, goal.name),
    );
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
    const display = resolveName(req.recipient, req.recipientUsername);
    const entry = byRecipient.get(key) ?? {
      label: t("web.people.memberEffects.goesToHeading", {
        name: `\u2068${display}\u2069`,
      }),
      lines: [],
    };
    entry.lines.push(label);
    byRecipient.set(key, entry);
  }
  for (const [key, entry] of byRecipient) {
    sections.push({
      id: `recipient:${key}`,
      heading: entry.label,
      contentStyle: "plain",
      content: entry.lines.map((line, index) => (
        <p key={`${key}:${String(index)}`}>{line}</p>
      )),
    });
  }

  const privateHandoffs: ConfirmDialogRow[] = [];
  if (impact.privateGoals?.goals) {
    const { goals, spaces } = impact.privateGoals;
    privateHandoffs.push([
      t("web.people.memberEffects.privateGoals", { count: goals, spaces }),
      t("web.people.memberEffects.itsSpaceOwner"),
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
      t("web.people.memberEffects.goToDeciders", { total: requests }),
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
      heading: t("web.people.memberEffects.privateHandoffsHeading"),
      rows: privateHandoffs,
    });
  }

  const ownership = ownerLines(t, format, impact, viewerId, resolveName);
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
  const resolveName = displayNameResolver(t, impact);
  const totals = summarizeTotals(impact, resolveName);
  const recipients = totals.recipientNames;

  const singleAgent = totals.agents.length === 1 ? totals.agents[0] : undefined;

  const canceledRow: ConfirmDialogRow | undefined =
    totals.tasksCanceled > 0
      ? [
          t("web.people.memberEffects.canceledSummary", {
            count: totals.tasksCanceled,
          }),
          t("web.people.memberEffects.canceled"),
          "canceled-work",
        ]
      : undefined;

  const withdrawnRow: ConfirmDialogRow | undefined =
    totals.withdrawnTotal > 0
      ? [
          t("web.people.memberEffects.withdrawnCount", {
            count: totals.withdrawnTotal,
          }),
          t("web.people.memberEffects.withdrawn"),
          "withdrawn-work",
        ]
      : undefined;

  const combinedStopsRow: ConfirmDialogRow | undefined =
    totals.tasksCanceled > 0 && totals.withdrawnTotal > 0
      ? [
          t("web.people.memberEffects.stopsSummary", {
            tasks: totals.tasksCanceled,
            requests: totals.withdrawnTotal,
          }),
          t("web.people.memberEffects.stopsValue"),
          "stops",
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
  const privateYours = impact.privateSpaceOwners?.yours ?? 0;
  const totalNewOwnerSpaces = ownerGroups.length + privateOwners;
  const singleSpaceOwner =
    ownerGroups.length === 1 && privateOwners === 0
      ? ownerGroups[0]
      : undefined;
  const { readers: gainingReaders, nonGainingVisible } =
    collectGainingReaders(impact);
  const otherPrivateOwners = Math.max(0, privateOwners - privateYours);
  const otherPromotions = nonGainingVisible + otherPrivateOwners;
  const gainingReaderNames = format.list(
    gainingReaders.map(
      (owner) => `\u2068${resolveName(owner.name, owner.username)}\u2069`,
    ),
    "and",
  );
  const ownerRow: ConfirmDialogRow | undefined = singleSpaceOwner
    ? [
        peopleText(t, singleSpaceOwner.name),
        singleSpaceOwner.owners.some(({ id }) => id === viewerId) &&
        singleSpaceOwner.owners.length === 1
          ? t("web.people.memberEffects.newOwnerYou")
          : singleSpaceOwner.owners.length === 1 && singleSpaceOwner.owners[0]
            ? (() => {
                const owner = singleSpaceOwner.owners[0];
                const label = `\u2068${resolveName(owner.name, owner.username)}\u2069`;
                const reads =
                  singleSpaceOwner.private &&
                  (singleSpaceOwner.gainingOwnerIds ?? []).includes(owner.id);
                return reads
                  ? t("web.people.memberEffects.newOwnerReads", { name: label })
                  : t("web.people.memberEffects.newOwnerPerson", {
                      name: label,
                    });
              })()
            : t("web.people.memberEffects.newOwnerPeople", {
                names: format.list(
                  singleSpaceOwner.owners.map(({ id, name, username }) => {
                    const label = `\u2068${resolveName(name, username)}\u2069`;
                    return singleSpaceOwner.private &&
                      (singleSpaceOwner.gainingOwnerIds ?? []).includes(id)
                      ? t("web.people.memberEffects.gainsReadAccess", {
                          name: label,
                        })
                      : label;
                  }),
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
          gainingReaders.length > 0 && privateYours > 0 && otherPromotions > 0
            ? t("web.people.memberEffects.newOwnersReadersYoursAndOthers", {
                names: gainingReaderNames,
                yours: privateYours,
                count: otherPromotions,
              })
            : gainingReaders.length > 0 && privateYours > 0
              ? t("web.people.memberEffects.newOwnersReadersWithYours", {
                  names: gainingReaderNames,
                  yours: privateYours,
                })
              : gainingReaders.length > 0 && otherPromotions > 0
                ? t("web.people.memberEffects.newOwnersReadersAndOthers", {
                    names: gainingReaderNames,
                    count: otherPromotions,
                  })
                : gainingReaders.length > 0
                  ? t("web.people.memberEffects.newOwnersReaders", {
                      names: gainingReaderNames,
                    })
                  : privateYours > 0
                    ? t("web.people.memberEffects.newOwnersWithYours", {
                        yours: privateYours,
                      })
                    : t("web.people.memberEffects.newOwnersValue"),
          "new-owners",
        ]
      : undefined;

  const handoffTotal = totals.assignedGoals + totals.assignedRequests;
  const visibleGoals = impact.goals ?? [];
  const visibleRequestCount = (impact.requests ?? [])
    .filter((req) => req.recipient !== null)
    .reduce((sum, req) => sum + (req.count ?? 1), 0);
  const handoffLabel =
    visibleGoals.length === 1 && visibleGoals[0]
      ? (() => {
          const goalTitle = isolate(t, visibleGoals[0].name);
          return visibleRequestCount > 0
            ? t("web.people.memberEffects.goalSummaryWithMore", {
                name: goalTitle,
                more: t("web.people.memberEffects.withdrawnCount", {
                  count: visibleRequestCount,
                }),
              })
            : t("web.people.memberEffects.goalSummaryLabel", {
                name: goalTitle,
              });
        })()
      : t("web.people.memberEffects.handoffCounts", {
          goals: totals.assignedGoals,
          requests: totals.assignedRequests,
        });
  const handoffRow: ConfirmDialogRow | undefined =
    handoffTotal > 0
      ? [
          handoffLabel,
          recipientLabel(
            t,
            handoffTotal,
            recipients,
            totals.privateHandoffCount,
          ),
          "handoffs",
        ]
      : undefined;

  const stopsRows =
    combinedStopsRow && (ownerRow || handoffRow || unassignedRow)
      ? [combinedStopsRow]
      : [
          ...(canceledRow ? [canceledRow] : []),
          ...(withdrawnRow ? [withdrawnRow] : []),
        ];
  const candidateRows = [
    ...(ownerRow ? [ownerRow] : []),
    ...(handoffRow ? [handoffRow] : []),
    ...stopsRows,
    ...(unassignedRow ? [unassignedRow] : []),
  ];
  const desktopFacts = candidateRows.slice(0, 3);
  const facts = refusedWithoutPreview || phone ? [] : desktopFacts;

  const shortName = isolate(t, firstName(name));
  const baseAccess = refusedWithoutPreview
    ? undefined
    : impact.access !== undefined
      ? peopleText(t, impact.access)
      : phone
        ? totals.agents.length === 1 && singleAgent
          ? t("web.people.memberEffects.losesAccessWithAgentPhone", {
              name: shortName,
              agent: isolate(t, singleAgent.agent.name),
            })
          : totals.agents.length > 1
            ? t("web.people.memberEffects.losesAccessWithAgentsPhone", {
                name: shortName,
                count: totals.agents.length,
              })
            : t("web.people.memberEffects.losesAccessPhone", {
                name: shortName,
              })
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
  if (
    !refusedWithoutPreview &&
    impact.access !== undefined &&
    totals.agents.length > 0
  ) {
    summaryParts.push(
      totals.agents.length === 1 && singleAgent
        ? t("web.people.memberEffects.agentLosesAccessToo", {
            agent: isolate(t, singleAgent.agent.name),
          })
        : t("web.people.memberEffects.agentsLoseAccessToo", {
            count: totals.agents.length,
          }),
    );
  }
  if (!refusedWithoutPreview && phone) {
    const phoneOutcome = phoneOutcomeSentence(
      t,
      impact,
      totals.tasksCanceled,
      totals.withdrawnTotal,
      recipients,
    );
    if (phoneOutcome) summaryParts.push(phoneOutcome);
    if (privateYours > 0) {
      summaryParts.push(
        t("web.people.memberEffects.newOwnerPrivateYours", {
          count: privateYours,
        }),
      );
    }
    if (otherPrivateOwners > 0) {
      summaryParts.push(
        t("web.people.memberEffects.newOwnersPrivateCount", {
          count: otherPrivateOwners,
        }),
      );
    }
    if (gainingReaders.length > 0) {
      const uniqueSpaces = new Set(
        gainingReaders.flatMap((reader) => [...reader.spaces]),
      );
      if (uniqueSpaces.size === 1) {
        const space = isolate(t, [...uniqueSpaces][0] ?? "");
        summaryParts.push(
          gainingReaders.length === 1
            ? t("web.people.memberEffects.newOwnerPrivateReads", {
                name: gainingReaderNames,
                space,
              })
            : t("web.people.memberEffects.newOwnersPrivateReads", {
                names: gainingReaderNames,
                space,
              }),
        );
      } else {
        summaryParts.push(
          t("web.people.memberEffects.newOwnersPrivateReadsSpaces", {
            names: gainingReaderNames,
            count: uniqueSpaces.size,
          }),
        );
      }
    }
  }
  if (
    !refusedWithoutPreview &&
    totals.unassignedRequests > 0 &&
    !(unassignedRow && facts.includes(unassignedRow))
  ) {
    summaryParts.push(
      t("web.people.memberEffects.summaryUnassigned", {
        count: totals.unassignedRequests,
      }),
    );
  }

  const description =
    summaryParts.length > 0 ? summaryParts.join(" ") : undefined;
  const details = refusedWithoutPreview
    ? []
    : buildDetailSections(t, format, name, impact, viewerId, resolveName);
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
