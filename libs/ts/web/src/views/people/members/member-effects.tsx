"use client";

import { useTranslations } from "#translator";
import { AgentFace } from "@lorebay/ui/at-work-now";
import {
  ConfirmDialog,
  type ConfirmDialogSection,
  type ConfirmDialogSummaryRow,
} from "@lorebay/ui/confirm-dialog";
import { HarnessLogo } from "@lorebay/ui/harness-logo";
import { Notice } from "@lorebay/ui/notice";
import { OutcomeLine, type WriteOutcome } from "@lorebay/ui/outcome-line";
import { useFormats, type Formats } from "@lorebay/ui/format";
import type { Translate } from "@lorebay/ui/messages";
import { peopleText, type RemovalImpact } from "./model";
import styles from "./members.module.css";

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
  const access =
    impact.access !== undefined
      ? peopleText(t, impact.access)
      : t("web.people.memberEffects.losesAccess", names);
  const stops = stoppedEffects(t, format, impact);
  const handoffs: EffectRow[] = [
    ...(impact.goals ?? []).map(({ id, name, recipient }): EffectRow => [
      t("web.people.memberEffects.goal", { name: isolate(t, name) }),
      <bdi>{peopleText(t, recipient)}</bdi>,
      id,
    ]),
    ...(impact.requests ?? []).map(
      ({ id, name, count, recipient }): EffectRow => [
        count === undefined
          ? t("web.people.memberEffects.request", { name: isolate(t, name) })
          : t("web.people.memberEffects.requestsInSpace", {
              count,
              space: isolate(t, name),
            }),
        recipient === null ? (
          t("web.people.memberEffects.nobodyYet")
        ) : (
          <bdi>{peopleText(t, recipient)}</bdi>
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
  const sections: ConfirmDialogSection[] = [
    {
      heading: t("web.people.memberEffects.access"),
      contentStyle: "plain",
      content:
        impact.access !== undefined ? (
          <p>{access}</p>
        ) : (
          <>
            <p>{access}</p>
            <p>{t("web.people.memberEffects.theirWorkStaysAsA")}</p>
          </>
        ),
    },
  ];
  if (stops.length)
    sections.push({
      heading: t("web.people.memberEffects.whatStops"),
      rows: stops,
    });
  const ownership = ownerLines(t, format, impact, viewerId);
  if (handoffs.length || ownership.length)
    sections.push({
      heading: t("web.people.memberEffects.whoTakesOver"),
      ...(handoffs.length > 0 && { rows: handoffs }),
      contentStyle: "plain",
      content: ownership,
    });
  if (impact.hostLines?.length)
    sections.push({
      heading: t("web.people.memberEffects.otherEffects"),
      contentStyle: "plain",
      content: (
        <p className={styles.effectLines}>
          {peopleText(t, impact.hostLines.join("\n"))}
        </p>
      ),
    });
  const summaryRows: ConfirmDialogSummaryRow[] = [];
  const namedOwners = impact.spaceOwners ?? [];
  const privateOwnerCount = impact.privateSpaceOwners?.spaces ?? 0;
  const totalOwnerSpaces = namedOwners.length + privateOwnerCount;
  if (totalOwnerSpaces > 0) {
    const firstSpace = namedOwners[0];
    const onlyOwner = firstSpace?.owners[0];
    if (
      totalOwnerSpaces === 1 &&
      firstSpace &&
      firstSpace.owners.length === 1 &&
      onlyOwner
    ) {
      summaryRows.push({
        id: "summary-owner",
        label: isolate(t, firstSpace.name),
        value:
          onlyOwner.id === viewerId
            ? t("web.people.memberEffects.summaryOwnerYou")
            : t("web.people.memberEffects.summaryOwnerPerson", {
                name: isolate(t, onlyOwner.name),
              }),
      });
    } else if (namedOwners.length === 0 && privateOwnerCount > 0) {
      const yours = impact.privateSpaceOwners?.yours ?? 0;
      summaryRows.push({
        id: "summary-owner",
        label: t("web.people.memberEffects.summaryPrivateSpaces", {
          count: privateOwnerCount,
        }),
        value:
          yours === privateOwnerCount
            ? t("web.people.memberEffects.summaryOwnerYou")
            : t("web.people.memberEffects.summaryOwnerMultiple"),
      });
    } else {
      summaryRows.push({
        id: "summary-owner",
        label: t("web.people.memberEffects.summarySpaces", {
          count: totalOwnerSpaces,
        }),
        value: t("web.people.memberEffects.summaryOwnerMultiple"),
      });
    }
  }
  const namedGoals = impact.goals ?? [];
  const privateGoalCount = impact.privateGoals?.goals ?? 0;
  const totalGoals = namedGoals.length + privateGoalCount;
  if (totalGoals > 0) {
    if (totalGoals === 1 && namedGoals[0]) {
      summaryRows.push({
        id: "summary-goals",
        label: t("web.people.memberEffects.summaryGoal", {
          name: isolate(t, namedGoals[0].name),
        }),
        value: t("web.people.memberEffects.summaryPassesTo", {
          name: isolate(t, namedGoals[0].recipient),
        }),
      });
    } else if (namedGoals.length === 0 && privateGoalCount > 0) {
      summaryRows.push({
        id: "summary-goals",
        label: t("web.people.memberEffects.summaryPrivateGoal", {
          count: privateGoalCount,
        }),
        value: t("web.people.memberEffects.summarySpaceOwner"),
      });
    } else {
      const recipients = new Set(namedGoals.map((goal) => goal.recipient));
      const onlyRecipient = [...recipients][0];
      summaryRows.push({
        id: "summary-goals",
        label: t("web.people.memberEffects.summaryGoals", {
          count: totalGoals,
        }),
        value:
          recipients.size === 1 && privateGoalCount === 0 && onlyRecipient
            ? t("web.people.memberEffects.summaryPassesTo", {
                name: isolate(t, onlyRecipient),
              })
            : t("web.people.memberEffects.summaryMultipleRecipients"),
      });
    }
  }
  const canceledTasks =
    (impact.agents ?? []).reduce((sum, agent) => sum + (agent.tasks ?? 0), 0) +
    (impact.privateTasks?.tasks ?? 0);
  if (canceledTasks > 0 && summaryRows.length < 3) {
    summaryRows.push({
      id: "summary-tasks",
      label: t("web.people.memberEffects.summaryTasksCanceled", {
        count: canceledTasks,
      }),
      value: t("web.people.memberEffects.summaryAgentsDisconnect"),
    });
  }
  const requestCount =
    (impact.requests ?? []).reduce(
      (sum, request) => sum + (request.count ?? 1),
      0,
    ) +
    (impact.privateRequests?.requests ?? 0) +
    (impact.privateRequests?.unassigned ?? 0);
  if (requestCount > 0 && summaryRows.length < 3) {
    summaryRows.push({
      id: "summary-requests",
      label: t("web.people.memberEffects.summaryRequests", {
        count: requestCount,
      }),
      value: t("web.people.memberEffects.summaryMultipleRecipients"),
    });
  }
  const hasAgents = (impact.agents?.length ?? 0) > 0;
  const hasDetails =
    stops.length > 0 || handoffs.length > 0 || ownership.length > 0;
  const description = hasDetails
    ? hasAgents
      ? t("web.people.memberEffects.descriptionWithAgents", names)
      : t("web.people.memberEffects.losesAccess", names)
    : t("web.people.memberEffects.descriptionNoWork", names);
  const phoneSummary = hasDetails
    ? t("web.people.memberEffects.phoneSummaryWork", names)
    : description;
  const alwaysVisible =
    impact.hostLines && impact.hostLines.length > 0 ? (
      <p className={styles.effectLines}>
        {peopleText(t, impact.hostLines.join("\n"))}
      </p>
    ) : undefined;
  const disclosureSections = sections.filter(
    (section) =>
      section.heading !== t("web.people.memberEffects.otherEffects") &&
      section.heading !== t("web.people.memberEffects.access"),
  );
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
      alwaysVisible={alwaysVisible}
      summaryRows={summaryRows}
      disclosureLabel={t("web.people.memberEffects.seeWhatChanges")}
      disclosureSections={disclosureSections}
      phoneBackLabel={t("web.people.memberEffects.back")}
      open
      presentation={phone ? "sheet" : "dialog"}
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
