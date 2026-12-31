"use client";

import { useTranslations } from "#translator";
import { ConfirmDialog } from "@lorebay/ui/confirm-dialog";
import { Notice } from "@lorebay/ui/notice";
import { OutcomeLine, type WriteOutcome } from "@lorebay/ui/outcome-line";
import type { Translate } from "@lorebay/ui/messages";
import {
  ChangeSummary,
  groupChangeRecipients,
  type ChangeSummaryItem,
  type ChangeSummaryPerson,
} from "@lorebay/ui/change-summary";
import { useFormats } from "@lorebay/ui/format";
import {
  changeAccessLine,
  changeSummaryFacts,
  changeStops,
  visiblePrivateAccess,
} from "../../../shell/change-summary-facts";
import { peopleText, type RemovalImpact } from "./model";
import styles from "./members.module.css";

const isolate = (t: Translate, value: string) =>
  `\u2068${peopleText(t, value)}\u2069`;

function* recipientItems(
  t: Translate,
  impact: RemovalImpact,
  viewerId: string,
): Iterable<[ChangeSummaryPerson, ChangeSummaryItem]> {
  for (const space of impact.spaceOwners ?? []) {
    for (const owner of space.owners) {
      yield [
        {
          ...owner,
          name: peopleText(t, owner.name),
          isYou: owner.id === viewerId,
        },
        {
          id: `space:${space.id}`,
          kind: "space",
          spaceId: space.id,
          label: peopleText(t, space.name),
          isPrivate: space.private,
          gainsAccess:
            space.private && space.gainingOwnerIds?.includes(owner.id),
        },
      ];
    }
  }
  for (const goal of impact.goals ?? []) {
    yield [
      {
        id: goal.recipientId ?? `goal:${goal.id}`,
        name: peopleText(t, goal.recipient),
        username: goal.recipientUsername,
        isYou: goal.recipientId === viewerId,
      },
      {
        id: `goal:${goal.id}`,
        kind: "goal",
        spaceId: goal.spaceId,
        label: peopleText(t, goal.name),
        spaceName: goal.spaceName && peopleText(t, goal.spaceName),
      },
    ];
  }
  for (const request of impact.requests ?? []) {
    if (request.recipient === null || request.count === 0) continue;
    yield [
      {
        id: request.recipientId ?? `request:${request.id}`,
        name: peopleText(t, request.recipient),
        username: request.recipientUsername,
        isYou: request.recipientId === viewerId,
      },
      {
        id: `requests:${request.id}`,
        kind: "requests",
        spaceId: request.spaceId,
        label: t("web.people.memberEffects.requests", {
          count: request.count ?? 1,
        }),
        spaceName: peopleText(t, request.name),
      },
    ];
  }
}

export function MemberEffects({
  phone,
  viewerId,
  viewer,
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
  viewer?: Pick<ChangeSummaryPerson, "name" | "photo">;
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
  const format = useFormats();
  const entries = [...recipientItems(t, impact, viewerId)];
  const privateYours = impact.privateSpaceOwners?.yours ?? 0;
  if (privateYours > 0) {
    entries.push([
      entries.find(([person]) => person.id === viewerId)?.[0] ?? {
        id: viewerId,
        name: "",
        isYou: true,
      },
      {
        id: "private-spaces",
        kind: "private_spaces",
        label: t("web.people.memberEffects.privateSpaceCount", {
          count: privateYours,
        }),
        isPrivate: true,
        gainsAccess: true,
      },
    ]);
  }
  const recipients = groupChangeRecipients(entries).map((recipient) =>
    recipient.person.isYou && viewer
      ? { ...recipient, person: { ...recipient.person, ...viewer } }
      : recipient,
  );
  const otherOwner = [
    [
      Math.max(0, (impact.privateSpaceOwners?.spaces ?? 0) - privateYours),
      "web.people.memberEffects.privateSpaces",
    ],
    [impact.privateGoals?.goals ?? 0, "web.people.memberEffects.privateGoals"],
    [
      impact.privateRequests?.requests ?? 0,
      "web.people.memberEffects.privateRequests",
    ],
  ] as const;
  const privateHandoffs = otherOwner
    .flatMap(([count, key]) => (count > 0 ? [t(key, { count })] : []))
    .join(" ");
  const agents = (impact.agents ?? []).map(
    ({ agent, tasks, taskRequests, plannedTasks, pursuits }) => ({
      ...agent,
      name: peopleText(t, agent.name),
      tasksCanceled: tasks,
      requestsWithdrawn: taskRequests,
      plannedTasksReturned: plannedTasks,
      goalsReleased: pursuits,
    }),
  );
  const otherWork = {
    tasksCanceled: impact.privateTasks?.tasks,
    plannedTasksReturned: impact.privateTasks?.plannedTasks,
    goalsReleased: impact.privateTasks?.pursuits,
    requestsWithdrawn:
      (impact.privateTasks?.taskRequests ?? 0) +
      (impact.withdrawnRequests ?? []).reduce(
        (sum, item) => sum + item.count,
        0,
      ),
  };
  const unassigned =
    (impact.privateRequests?.unassigned ?? 0) +
    (impact.requests ?? []).reduce(
      (sum, item) => sum + (item.recipient === null ? (item.count ?? 1) : 0),
      0,
    );
  const summaryCounts =
    unassigned > 0
      ? [
          t("web.people.memberEffects.requestsUnassigned", {
            count: unassigned,
          }),
        ]
      : [];
  const accessLine = changeAccessLine(t, format, impact);
  const effects = changeStops(t, agents, otherWork, summaryCounts, accessLine);
  const hasChanges = Boolean(
    recipients.length ||
    privateHandoffs ||
    agents.length ||
    effects.totalCounts.length ||
    accessLine,
  );
  const newlyReadable = visiblePrivateAccess(recipients);
  const privateWarning = newlyReadable
    ? {
        label: newlyReadable.space.label,
        value: newlyReadable.person.isYou
          ? t("web.changeSummary.youCanRead")
          : t("web.changeSummary.canRead", { name: newlyReadable.person.name }),
      }
    : privateYours
      ? {
          label: t("web.people.memberEffects.privateSpaceCount", {
            count: privateYours,
          }),
          value: t("web.changeSummary.youCanRead"),
        }
      : undefined;
  const affected = format.list(effects.totalCounts, "comma");
  const agentLabel =
    agents.length === 1
      ? agents[0]?.name
      : agents.length > 1
        ? t("web.changeSummary.agents", { count: agents.length })
        : undefined;
  const stops =
    [agentLabel, affected].filter(Boolean).join(" · ") || accessLine;
  const phoneWork = format.list(effects.phoneCounts, "and");
  const phoneEffects = [
    agentLabel
      ? t("web.changeSummary.agentAccessEnds", {
          agents: agents.length,
          name: isolate(t, agentLabel),
        })
      : !phoneWork && accessLine,
    phoneWork && t("web.changeSummary.effects", { work: phoneWork }),
    newlyReadable &&
      t(
        newlyReadable.person.isYou
          ? "web.changeSummary.youCanReadSpace"
          : "web.changeSummary.canReadSpace",
        {
          name: isolate(t, newlyReadable.person.name),
          space: isolate(t, newlyReadable.space.label),
        },
      ),
    privateYours > 0 &&
      t("web.people.memberEffects.privateYours", { count: privateYours }),
  ]
    .filter(Boolean)
    .join(" ");

  const transfers = format.list(
    (
      [
        [
          (impact.spaceOwners?.length ?? 0) +
            (impact.privateSpaceOwners?.spaces ?? 0),
          "web.people.memberEffects.spaces",
        ],
        [
          (impact.goals?.length ?? 0) + (impact.privateGoals?.goals ?? 0),
          "web.people.memberEffects.goals",
        ],
        [
          (impact.privateRequests?.requests ?? 0) +
            (impact.requests ?? []).reduce(
              (sum, item) =>
                sum + (item.recipient === null ? 0 : (item.count ?? 1)),
              0,
            ),
          "web.people.memberEffects.requests",
        ],
      ] as const
    ).flatMap(([count, key]) => (count > 0 ? [t(key, { count })] : [])),
    "comma",
  );
  const description = impact.access
    ? peopleText(t, impact.access)
    : t("web.people.memberEffects.losesAccess", names);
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
      description={
        impact.refusal && !hasChanges && !impact.access
          ? undefined
          : phone && phoneEffects
            ? t("web.changeSummary.phoneSummary", {
                timing: description,
                effects: phoneEffects,
              })
            : description
      }
      facts={
        phone || !hasChanges
          ? undefined
          : changeSummaryFacts(
              privateWarning,
              { label: transfers, value: t("web.people.memberEffects.owners") },
              {
                label: stops ?? "",
                value: t("web.people.memberEffects.stops"),
              },
            )
      }
      consequences={hostLines}
      changes={
        hasChanges ? (
          <ChangeSummary
            passesOn={{ recipients, otherOwner: privateHandoffs }}
            stops={effects}
            stays={t("web.people.memberEffects.stays")}
          />
        ) : undefined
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
