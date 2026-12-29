"use client";

import { useTranslations } from "#translator";
import { AgentFace } from "@lorebay/ui/at-work-now";
import {
  ConfirmDialog,
  type ConfirmDialogSection,
  type ConfirmDialogSummaryRow,
} from "@lorebay/ui/confirm-dialog";
import { useMedia } from "@lorebay/ui/goal-live-road";
import { HarnessLogo } from "@lorebay/ui/harness-logo";
import { Notice } from "@lorebay/ui/notice";
import { OutcomeLine, type WriteOutcome } from "@lorebay/ui/outcome-line";
import { useFormats, type Formats } from "@lorebay/ui/format";
import type { Translate } from "@lorebay/ui/messages";
import { peopleText, type RemovalImpact, type RemovalRecipient } from "./model";
import styles from "./members.module.css";

const PHONE_SHEET_MEDIA = "(width < 600px)";

type EffectRow = NonNullable<ConfirmDialogSection["rows"]>[number];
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

function stoppedEffects(t: Translate, format: Formats, impact: RemovalImpact) {
  const rows: EffectRow[] = (impact.agents ?? []).map((effects) => {
    const { agent } = effects;
    const counts = workCounts(t, effects);
    return [
      <span className={styles.effectAgent} key={agent.id}>
        <AgentFace agent={agent} size="compact" />
        <span>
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
          {counts.length > 0 && (
            <span className={styles.effectCounts}>
              {format.list(
                counts.map((count) => <span key={count}>{count}</span>),
                "comma",
              )}
            </span>
          )}
        </span>
      </span>,
      t("web.people.memberEffects.disconnected"),
      agent.id,
    ];
  });
  if (impact.tokens)
    rows.push([
      t("web.people.memberEffects.tokens", { count: impact.tokens }),
      t("web.people.memberEffects.ends"),
    ]);
  if (impact.cliSignIns)
    rows.push([
      t("web.people.memberEffects.cliSignIns", { count: impact.cliSignIns }),
      t("web.people.memberEffects.ends"),
    ]);
  if (impact.webhooks)
    rows.push([
      t("web.people.memberEffects.webhooks", { count: impact.webhooks }),
      t("web.people.memberEffects.ends"),
    ]);
  if (impact.privateTasks) {
    const { tasks, plannedTasks, taskRequests, pursuits, spaces } =
      impact.privateTasks;
    const hasOtherCounts = Boolean(plannedTasks || taskRequests || pursuits);
    if (hasOtherCounts) {
      const counts = workCounts(t, impact.privateTasks);
      rows.push([
        <span key="private-tasks">
          <strong>
            {t("web.people.memberEffects.inPrivateSpaces", { spaces })}
          </strong>
          <span className={styles.effectCounts}>
            {format.list(
              counts.map((count) => <span key={count}>{count}</span>),
              "comma",
            )}
          </span>
        </span>,
        "",
        "private-tasks",
      ]);
    } else if (tasks) {
      rows.push([
        t("web.people.memberEffects.privateTasks", {
          count: tasks,
          spaces,
        }),
        t("web.people.memberEffects.canceled"),
      ]);
    }
  }
  for (const { id, spaceName, count } of impact.withdrawnRequests ?? []) {
    if (!count) continue;
    rows.push([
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
  return rows;
}

function recipientLabels(t: Translate, impact: RemovalImpact) {
  const byId = new Map<string, RemovalRecipient>();
  const record = (person: RemovalRecipient) => {
    if (!byId.has(person.id)) byId.set(person.id, person);
  };
  for (const goal of impact.goals ?? []) record(goal.recipient);
  for (const request of impact.requests ?? []) {
    if (request.recipient) record(request.recipient);
  }
  const counts = new Map<string, number>();
  for (const person of byId.values()) {
    counts.set(person.name, (counts.get(person.name) ?? 0) + 1);
  }
  return (person: RemovalRecipient) => {
    const colliding = (counts.get(person.name) ?? 0) > 1;
    const base = peopleText(t, person.name);
    return colliding && person.username
      ? `${base} (@${person.username})`
      : base;
  };
}

function ownerLines(
  t: Translate,
  format: Formats,
  impact: RemovalImpact,
  viewerId: string,
) {
  type SpaceOwner = NonNullable<RemovalImpact["spaceOwners"]>[number];
  type Owners = SpaceOwner["owners"];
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
    const formatOwner = (owner: Owners[number]) => {
      const label = isolate(t, owner.name);
      return group.gainingIds.has(owner.id)
        ? t("web.people.memberEffects.gainsReadAccess", { name: label })
        : label;
    };
    const others = group.owners.filter(({ id }) => id !== viewerId);
    const names = format.list(others.map(formatOwner), "and");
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

function buildOwnerSummaryRow(
  t: Translate,
  impact: RemovalImpact,
  viewerId: string,
): ConfirmDialogSummaryRow | undefined {
  const namedOwners = impact.spaceOwners ?? [];
  const privateOwnerCount = impact.privateSpaceOwners?.spaces ?? 0;
  const privateYours = impact.privateSpaceOwners?.yours ?? 0;
  const totalOwnerSpaces = namedOwners.length + privateOwnerCount;
  if (totalOwnerSpaces === 0) return undefined;
  const firstSpace = namedOwners[0];
  const onlyOwner = firstSpace?.owners[0];
  if (
    totalOwnerSpaces === 1 &&
    firstSpace &&
    firstSpace.owners.length === 1 &&
    onlyOwner
  ) {
    const gainsAccess =
      firstSpace.private &&
      (firstSpace.gainingOwnerIds ?? []).includes(onlyOwner.id);
    const name = isolate(t, onlyOwner.name);
    return {
      id: "summary-owner",
      label: isolate(t, firstSpace.name),
      value:
        onlyOwner.id === viewerId
          ? t("web.people.memberEffects.summaryOwnerYou")
          : gainsAccess
            ? t("web.people.memberEffects.summaryOwnerReads", { name })
            : t("web.people.memberEffects.summaryOwnerPerson", { name }),
    };
  }
  if (namedOwners.length === 0 && privateOwnerCount > 0) {
    return {
      id: "summary-owner",
      label: t("web.people.memberEffects.summaryPrivateSpaces", {
        count: privateOwnerCount,
      }),
      value:
        privateYours === privateOwnerCount
          ? t("web.people.memberEffects.summaryOwnerYou")
          : privateYours > 0
            ? t("web.people.memberEffects.summaryOwnerWithPrivate", {
                yours: privateYours,
              })
            : t("web.people.memberEffects.summaryOwnerMultiple"),
    };
  }
  return {
    id: "summary-owner",
    label: t("web.people.memberEffects.summarySpaces", {
      count: totalOwnerSpaces,
    }),
    value:
      privateYours > 0
        ? t("web.people.memberEffects.summaryOwnerWithPrivate", {
            yours: privateYours,
          })
        : t("web.people.memberEffects.summaryOwnerMultiple"),
  };
}

function buildGoalSummaryRow(
  t: Translate,
  impact: RemovalImpact,
  labelFor: (person: RemovalRecipient) => string,
): ConfirmDialogSummaryRow | undefined {
  const namedGoals = impact.goals ?? [];
  const privateGoalCount = impact.privateGoals?.goals ?? 0;
  const totalGoals = namedGoals.length + privateGoalCount;
  if (totalGoals === 0) return undefined;
  if (totalGoals === 1 && namedGoals[0]) {
    const goal = namedGoals[0];
    return {
      id: "summary-goals",
      label: goal.spaceName
        ? t("web.people.memberEffects.summaryGoal", {
            name: isolate(t, goal.name),
            space: isolate(t, goal.spaceName),
          })
        : isolate(t, goal.name),
      value: t("web.people.memberEffects.summaryPassesTo", {
        name: `\u2068${labelFor(goal.recipient)}\u2069`,
      }),
    };
  }
  if (namedGoals.length === 0 && privateGoalCount > 0) {
    return {
      id: "summary-goals",
      label: t("web.people.memberEffects.summaryPrivateGoal", {
        count: privateGoalCount,
      }),
      value: t("web.people.memberEffects.summarySpaceOwner"),
    };
  }
  const recipients = new Map<string, RemovalRecipient>();
  for (const goal of namedGoals)
    recipients.set(goal.recipient.id, goal.recipient);
  const onlyRecipient =
    recipients.size === 1 ? [...recipients.values()][0] : undefined;
  const recipientText = onlyRecipient
    ? `\u2068${labelFor(onlyRecipient)}\u2069`
    : undefined;
  return {
    id: "summary-goals",
    label: t("web.people.memberEffects.summaryGoals", {
      count: totalGoals,
    }),
    value:
      privateGoalCount > 0
        ? recipientText
          ? t("web.people.memberEffects.summaryGoalsMixed", {
              recipient: recipientText,
              count: privateGoalCount,
            })
          : t("web.people.memberEffects.summaryGoalsMixedMany", {
              count: privateGoalCount,
            })
        : recipientText
          ? t("web.people.memberEffects.summaryPassesTo", {
              name: recipientText,
            })
          : t("web.people.memberEffects.summaryMultipleRecipients"),
  };
}

function buildWorkSummaryRow(
  t: Translate,
  impact: RemovalImpact,
): ConfirmDialogSummaryRow | undefined {
  const canceledTasks =
    (impact.agents ?? []).reduce((sum, agent) => sum + (agent.tasks ?? 0), 0) +
    (impact.privateTasks?.tasks ?? 0);
  const transferredRequests =
    (impact.requests ?? []).reduce(
      (sum, request) =>
        sum + (request.recipient !== null ? (request.count ?? 1) : 0),
      0,
    ) + (impact.privateRequests?.requests ?? 0);
  const unassignedRequests =
    (impact.requests ?? []).reduce(
      (sum, request) =>
        sum + (request.recipient === null ? (request.count ?? 1) : 0),
      0,
    ) + (impact.privateRequests?.unassigned ?? 0);
  const parts: string[] = [];
  if (canceledTasks > 0) {
    parts.push(
      t("web.people.memberEffects.summaryTasksCanceled", {
        count: canceledTasks,
      }),
    );
  }
  if (transferredRequests > 0) {
    parts.push(
      t("web.people.memberEffects.summaryRequests", {
        count: transferredRequests,
      }),
    );
  }
  if (unassignedRequests > 0) {
    parts.push(
      t("web.people.memberEffects.summaryRequestsUnassigned", {
        count: unassignedRequests,
      }),
    );
  }
  if (parts.length === 0) {
    if (impact.cliSignIns) {
      parts.push(
        t("web.people.memberEffects.cliSignIns", { count: impact.cliSignIns }),
      );
    } else if (impact.tokens) {
      parts.push(
        t("web.people.memberEffects.tokens", { count: impact.tokens }),
      );
    } else if (impact.webhooks) {
      parts.push(
        t("web.people.memberEffects.webhooks", { count: impact.webhooks }),
      );
    } else {
      return undefined;
    }
    return {
      id: "summary-work",
      label: parts.join(" · "),
      value: t("web.people.memberEffects.summaryStopped"),
    };
  }
  const value =
    canceledTasks > 0 && (transferredRequests > 0 || unassignedRequests > 0)
      ? t("web.people.memberEffects.summaryWorkStatus")
      : canceledTasks > 0
        ? t("web.people.memberEffects.canceled")
        : transferredRequests > 0
          ? t("web.people.memberEffects.summaryMultipleRecipients")
          : t("web.people.memberEffects.summaryNoWorkLeft");
  return {
    id: "summary-work",
    label: parts.join(" · "),
    value,
  };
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
  const belowPhoneSheet = useMedia(PHONE_SHEET_MEDIA);
  const useSheet = belowPhoneSheet && Boolean(phone);
  const names = {
    name: isolate(t, name),
    organization: isolate(t, organization),
  };
  const labelFor = recipientLabels(t, impact);
  const stops = stoppedEffects(t, format, impact);
  const handoffs: EffectRow[] = [
    ...(impact.goals ?? []).map(
      ({ id, name: title, spaceName, recipient }): EffectRow => [
        spaceName
          ? t("web.people.memberEffects.goalInSpace", {
              name: isolate(t, title),
              space: isolate(t, spaceName),
            })
          : t("web.people.memberEffects.goal", { name: isolate(t, title) }),
        <bdi>{labelFor(recipient)}</bdi>,
        id,
      ],
    ),
    ...(impact.requests ?? []).map(
      ({ id, name: spaceName, count, recipient }): EffectRow => [
        count === undefined
          ? t("web.people.memberEffects.request", {
              name: isolate(t, spaceName),
            })
          : t("web.people.memberEffects.requestsInSpace", {
              count,
              space: isolate(t, spaceName),
            }),
        recipient === null ? (
          t("web.people.memberEffects.nobodyYet")
        ) : (
          <bdi>{labelFor(recipient)}</bdi>
        ),
        id,
      ],
    ),
  ];
  if (impact.privateGoals?.goals) {
    const { goals, spaces } = impact.privateGoals;
    handoffs.push([
      t("web.people.memberEffects.privateGoals", {
        count: goals,
        spaces: spaces,
      }),
      t("web.people.memberEffects.privateOwner", { spaces }),
    ]);
  }
  if (impact.privateRequests?.requests) {
    const { requests, spaces } = impact.privateRequests;
    handoffs.push([
      t("web.people.memberEffects.privateRequests", {
        count: requests,
        spaces: spaces,
      }),
      t("web.people.memberEffects.privateOwner", { spaces }),
      "private-requests",
    ]);
  }
  if (impact.privateRequests?.unassigned) {
    handoffs.push([
      t("web.people.memberEffects.privateRequestsUnassigned", {
        count: impact.privateRequests.unassigned,
      }),
      t("web.people.memberEffects.nobodyYet"),
      "private-requests-unassigned",
    ]);
  }
  const disclosureSections: ConfirmDialogSection[] = [];
  if (stops.length)
    disclosureSections.push({
      heading: t("web.people.memberEffects.whatStops"),
      rows: stops,
    });
  const ownership = ownerLines(t, format, impact, viewerId);
  if (handoffs.length || ownership.length)
    disclosureSections.push({
      heading: t("web.people.memberEffects.whoTakesOver"),
      ...(handoffs.length > 0 && { rows: handoffs }),
      contentStyle: "plain",
      content: ownership,
    });
  const summaryRows = [
    buildOwnerSummaryRow(t, impact, viewerId),
    buildGoalSummaryRow(t, impact, labelFor),
    buildWorkSummaryRow(t, impact),
  ].filter((row): row is ConfirmDialogSummaryRow => row !== undefined);
  const hasAgents = (impact.agents?.length ?? 0) > 0;
  const serverAccess =
    impact.access !== undefined ? peopleText(t, impact.access) : undefined;
  const description = serverAccess
    ? serverAccess
    : hasAgents
      ? t("web.people.memberEffects.descriptionWithAgents", names)
      : t("web.people.memberEffects.descriptionNoWork", names);
  const phoneSummary = serverAccess
    ? serverAccess
    : t("web.people.memberEffects.phoneSummary", names);
  const showWorkStays =
    serverAccess === undefined &&
    (hasAgents ||
      stops.length > 0 ||
      handoffs.length > 0 ||
      ownership.length > 0);
  const alwaysVisible =
    showWorkStays || (impact.hostLines && impact.hostLines.length > 0) ? (
      <>
        {showWorkStays && (
          <p className={styles.effectLines}>
            {t("web.people.memberEffects.theirWorkStaysAsA")}
          </p>
        )}
        {impact.hostLines && impact.hostLines.length > 0 && (
          <p className={styles.effectLines}>
            {peopleText(t, impact.hostLines.join("\n"))}
          </p>
        )}
      </>
    ) : undefined;
  const showFooterNotice = Boolean(
    previewChanged ||
    (outcome && (outcome.kind !== "pending" || outcome.message)),
  );
  return (
    <ConfirmDialog
      variant="summary"
      width="question"
      description={description}
      phoneSummary={phoneSummary}
      phoneSummaryRows={summaryRows}
      alwaysVisible={alwaysVisible}
      summaryRows={summaryRows}
      disclosureLabel={t("web.people.memberEffects.seeWhatChanges")}
      disclosureSections={disclosureSections}
      phoneBackLabel={t("web.people.memberEffects.back")}
      open
      presentation={useSheet ? "sheet" : "dialog"}
      tone="danger"
      title={t("web.people.memberEffects.removeTitle", names)}
      cancelLabel={t("web.people.memberEffects.cancel")}
      confirmLabel={t("web.people.memberEffects.remove")}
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
