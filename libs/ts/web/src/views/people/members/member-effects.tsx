"use client";

import { useTranslations } from "#translator";
import { ConfirmDialog } from "@lorebay/ui/confirm-dialog";
import { Notice } from "@lorebay/ui/notice";
import { OutcomeLine, type WriteOutcome } from "@lorebay/ui/outcome-line";
import type { Translate } from "@lorebay/ui/messages";
import {
  ImpactFace,
  ImpactSummary,
  groupChangeRecipients,
  type ChangeSummaryItem,
  type ChangeSummaryPerson,
} from "@lorebay/ui/change-summary";
import { useFormats } from "@lorebay/ui/format";
import { personFirstName } from "@lorebay/ui/person-initials";
import {
  buildImpactSummaryModel,
  departureHref,
} from "../../../shell/change-summary-facts";
import { peopleText, type RemovalImpact } from "./model";
import styles from "./members.module.css";

const isolate = (t: Translate, value: string) =>
  `\u2068${peopleText(t, value)}\u2069`;

function* recipientItems(
  t: Translate,
  impact: RemovalImpact,
  viewerId: string,
  namespace: string | undefined,
  webBase: string,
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
          href: departureHref(webBase, namespace, space.spaceSlug),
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
        href: departureHref(webBase, namespace, goal.spaceSlug, {
          kind: "goal",
          key: goal.key,
        }),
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
        count: request.count ?? 1,
        spaceId: request.spaceId,
        label: t("web.changeSummary.openRequests"),
        spaceName: peopleText(t, request.name),
        href: departureHref(webBase, namespace, request.spaceSlug),
      },
    ];
  }
}

function privateDepartureNotes(
  t: Translate,
  format: ReturnType<typeof useFormats>,
  impact: RemovalImpact,
  showViewer: boolean,
) {
  const privateOwners = impact.privateSpaceOwners;
  const yours = privateOwners?.yours ?? 0;
  const notes = [
    ["yours", showViewer ? 0 : yours],
    ["spaces", Math.max(0, (privateOwners?.spaces ?? 0) - yours)],
    ["goals", impact.privateGoals?.goals ?? 0],
    ["requests", impact.privateRequests?.requests ?? 0],
  ] as const;
  return notes.flatMap(([kind, count]) =>
    count > 0
      ? [
          {
            id: `private-${kind}`,
            label: t("web.changeSummary.privateHandoff", { kind }),
            detail: format.number(count),
          },
        ]
      : [],
  );
}

export function MemberEffects({
  phone,
  viewerId,
  viewer,
  name,
  leavingOrganization,
  photo,
  namespaceSlug,
  webBase = "",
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
  leavingOrganization?: string;
  photo?: string | null;
  namespaceSlug?: string;
  webBase?: string;
  impact: RemovalImpact;
  outcome?: WriteOutcome;
  previewChanged?: boolean;
  onClose: () => void;
  onConfirm: () => Promise<boolean>;
  finalFocus: () => HTMLElement | null;
}) {
  const t = useTranslations();
  const format = useFormats();
  const firstName = isolate(t, personFirstName(name));
  const usersFile = impact.refusalCode === "person.users_file";
  const waiting = usersFile || Boolean(impact.refusal);
  const entries = [
    ...recipientItems(t, impact, viewerId, namespaceSlug, webBase),
  ];
  const privateYours = impact.privateSpaceOwners?.yours ?? 0;
  if (viewer && privateYours > 0) {
    entries.push([
      { ...viewer, id: viewerId, isYou: true },
      {
        id: "private-spaces",
        kind: "private_spaces",
        label: t("web.changeSummary.privateSpace", {
          count: privateYours,
        }),
      },
    ]);
  }
  const recipients = groupChangeRecipients(entries).map((recipient) =>
    recipient.person.isYou && viewer
      ? { ...recipient, person: { ...recipient.person, ...viewer } }
      : recipient,
  );
  const agents = (impact.agents ?? []).map(
    ({ agent, tasks, taskRequests, plannedTasks, pursuits, ...work }) => ({
      ...agent,
      ...work,
      name: peopleText(t, agent.name),
      namespace: namespaceSlug,
      tasksCanceled: tasks,
      requestsWithdrawn: taskRequests,
      plannedTasksReturned: plannedTasks,
      goalsReleased: pursuits,
    }),
  );
  const unassigned = (impact.requests ?? []).filter(
    ({ recipient }) => recipient === null,
  );
  const unassignedPrivate = impact.privateRequests?.unassigned ?? 0;
  const model = buildImpactSummaryModel(t, format, {
    webBase,
    agents,
    recipients,
    privateWork: {
      tasksCanceled: impact.privateTasks?.tasks,
      plannedTasksReturned: impact.privateTasks?.plannedTasks,
      goalsReleased: impact.privateTasks?.pursuits,
      requestsWithdrawn: impact.privateTasks?.taskRequests,
    },
    withdrawals: impact.withdrawnRequests?.map((row) => ({
      ...row,
      namespace: namespaceSlug,
    })),
    unassignedPrivate,
    unassigned:
      unassignedPrivate +
      unassigned.reduce((sum, row) => sum + (row.count ?? 1), 0),
    unassignedRows: unassigned.map((row) => ({
      id: row.id,
      label: peopleText(t, row.name),
      count: row.count,
      href: departureHref(webBase, namespaceSlug, row.spaceSlug),
    })),
  });
  const privateAccess = [
    ["you", impact.privateSpaceOwners?.accessForYou ?? 0],
    ["others", impact.privateSpaceOwners?.accessForOthers ?? 0],
  ] as const;
  const access = [
    ...(model.access ?? []),
    ...privateAccess.flatMap(([who, count]) =>
      count > 0
        ? [
            {
              id: `private-access:${who}`,
              label:
                who === "you"
                  ? t("web.changeSummary.you")
                  : t("web.changeSummary.otherOwners"),
              detail: t("web.changeSummary.privateSpace", { count }),
            },
          ]
        : [],
    ),
  ];
  const pending = outcome?.kind === "pending";
  const hostLines = impact.hostLines ?? [];
  const showNotice =
    previewChanged ||
    hostLines.length > 0 ||
    (!waiting && outcome && (!pending || outcome.message));
  return (
    <ConfirmDialog
      open
      className={styles.removalDialog}
      layout={leavingOrganization && phone ? "membership-departure" : "impact"}
      closeInHeader={Boolean(leavingOrganization)}
      width={waiting ? "question" : "reading"}
      presentation={phone ? "sheet" : "dialog"}
      tone="danger"
      face={<ImpactFace name={name} photo={photo} />}
      title={
        usersFile
          ? t("web.people.memberEffects.usersFileTitle", { name: firstName })
          : leavingOrganization
            ? t("web.people.memberEffects.leaveOrganization", {
                organization: isolate(t, leavingOrganization),
              })
            : t("web.people.memberEffects.removeFrom", {
                name: isolate(t, name),
              })
      }
      description={
        usersFile
          ? t("web.people.memberEffects.usersFileDetail", { name: firstName })
          : (impact.refusal ??
            (leavingOrganization ? impact.access : undefined))
      }
      effectsNote={
        waiting
          ? undefined
          : t(
              leavingOrganization && impact.access
                ? "web.people.memberEffects.signInsEnd"
                : "web.people.memberEffects.stays",
            )
      }
      notice={
        showNotice ? (
          <div className={styles.removalAnswer}>
            {hostLines.map((line, index) => (
              <p key={index}>{peopleText(t, line)}</p>
            ))}
            {previewChanged && (
              <Notice tone="warning" role="alert">
                {t("web.people.memberEffects.changed")}
              </Notice>
            )}
            {!waiting && <OutcomeLine outcome={outcome} />}
          </div>
        ) : undefined
      }
      cancelLabel={t(
        waiting || (leavingOrganization && phone)
          ? "web.people.memberEffects.close"
          : "web.people.memberEffects.keepName",
      )}
      confirmLabel={
        waiting
          ? undefined
          : leavingOrganization
            ? t("web.people.memberEffects.leave")
            : t("web.people.memberEffects.removeFirstName", { name: firstName })
      }
      confirmDisabled={outcome?.kind === "unknown"}
      confirmLoading={pending}
      finalFocus={finalFocus}
      onOpenChange={(open, details) => {
        if (!open && details.reason !== "action") onClose();
      }}
      onConfirm={async () => {
        if (!(await onConfirm())) throw new Error("The person wasn't removed.");
      }}
    >
      {!waiting && (
        <ImpactSummary
          {...model}
          access={access}
          takeoverNotes={privateDepartureNotes(
            t,
            format,
            impact,
            Boolean(viewer),
          )}
        />
      )}
    </ConfirmDialog>
  );
}
