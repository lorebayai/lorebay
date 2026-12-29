import { Link } from "@lorebay/ui/link";
import type { Translate } from "@lorebay/ui/messages";
import { Notice } from "@lorebay/ui/notice";
import { Fragment, type MouseEvent, type ReactNode } from "react";
import { basedRouteHref } from "../../../../shell/route-navigation";
import { PassesOn, type PassesOnRow } from "../../../../shell/passes-on";
import { routePath } from "../../../../routes";
import {
  normalizeConfirmationValue,
  type DeleteAccount,
  type DeletionRefusalOrg,
} from "./model";

export function deletionAlwaysVisible(
  t: Translate,
  deletion: DeleteAccount,
  onFollow: (event: MouseEvent<HTMLAnchorElement>, href: string) => void,
  webBase: string,
  refusal?: string,
  refusalOrgs?: readonly DeletionRefusalOrg[],
) {
  const hostLines = deletion.lines ?? [];
  const rows = deletionPassesOnRows(deletion);
  if (!refusal && hostLines.length === 0 && rows.length === 0) {
    return undefined;
  }
  return (
    <>
      {refusal && (
        <div>
          <Notice role="alert" tone="danger">
            {refusal}
          </Notice>
          {refusalOrgs && refusalOrgs.length > 0 && (
            <ul>
              {refusalOrgs.map((org) => {
                const href =
                  basedRouteHref(webBase, "members", {
                    namespace: org.slug,
                  }) ?? routePath("members", { namespace: org.slug });
                return (
                  <li key={org.id}>
                    <Link
                      href={href}
                      aria-label={t("web.account.profile.delete.membersLabel", {
                        name: org.name,
                      })}
                      onClick={(event) => {
                        onFollow(event, href);
                      }}
                    >
                      {org.name}: {t("web.account.profile.delete.members")}
                    </Link>
                  </li>
                );
              })}
            </ul>
          )}
        </div>
      )}
      {hostLines.length > 0 && (
        <div>
          {hostLines.map((line, index) => (
            <p key={index}>{line}</p>
          ))}
        </div>
      )}
      <PassesOn rows={rows} />
    </>
  );
}

export function deletionPassesOnRows(deletion: DeleteAccount): PassesOnRow[] {
  const rows: PassesOnRow[] = [];
  let questions = 0;
  for (const org of deletion.organizations) {
    for (const space of org.spaceOwners ?? []) {
      const gaining = new Set(space.private ? space.gainingOwnerIds : []);
      rows.push({
        kind: "space",
        id: `${org.id}:${space.spaceId}`,
        name: space.spaceName,
        isPrivate: space.private,
        owners: space.owners.map((owner) => ({
          id: owner.id,
          name: owner.name,
          username: owner.username,
          gainsAccess: gaining.has(owner.id),
        })),
      });
    }
    for (const goal of org.passingGoals ?? []) {
      rows.push({
        kind: "goal",
        id: `${org.id}:${goal.spaceId}:${goal.goalId}`,
        title: goal.title,
        spaceName: goal.spaceName,
        recipient: {
          id: goal.recipient.id,
          name: goal.recipient.name,
          username: goal.recipient.username,
        },
      });
    }
    for (const group of org.passingRequests ?? []) {
      if (group.recipient) questions += group.count;
    }
  }
  if (questions > 0) {
    rows.push({ kind: "questions", id: "questions", count: questions });
  }
  return rows;
}

export function deletionWhatEndsLine(
  t: Translate,
  deletion: DeleteAccount,
  includeWebhooks: boolean,
  exportHref: string | undefined,
  onFollow: (
    event: MouseEvent<HTMLAnchorElement>,
    href: string,
  ) => void = () => {},
): ReactNode {
  const personal = deletion.personal;
  let agents = 0;
  let tasksCanceled = 0;
  let plannedTasks = 0;
  let goalsReleased = 0;
  let withdrawn = 0;
  let unassigned = 0;
  let signIns = 0;
  let cliSignIns = 0;
  let tokens = 0;

  for (const org of deletion.organizations) {
    agents += org.agents.length;
    signIns += org.signIns;
    cliSignIns += org.cliSignIns ?? 0;
    tokens += org.tokens;
    for (const agent of org.agents) {
      tasksCanceled += agent.tasksCanceled;
      plannedTasks += agent.plannedTasksReturned;
      goalsReleased += agent.goalsReleased;
      withdrawn += agent.requests;
    }
    if (org.privateWork && org.privateWork.spaces > 0) {
      tasksCanceled += org.privateWork.tasksCanceled;
      plannedTasks += org.privateWork.plannedTasksReturned;
      goalsReleased += org.privateWork.goalsReleased;
      withdrawn += org.privateWork.requestsWithdrawn;
    }
    for (const group of org.withdrawnRequests ?? []) {
      withdrawn += group.count;
    }
    for (const group of org.passingRequests ?? []) {
      if (!group.recipient) unassigned += group.count;
    }
  }

  const parts: ReactNode[] = [t("web.account.profile.delete.timingSentence")];
  const formerOrgs = deletion.organizations.filter(
    (org) => org.staysAsFormerMember,
  );
  if (formerOrgs.length > 0) {
    const names = formerOrgs.map((org) => `\u2068${org.name}\u2069`).join(", ");
    parts.push(
      ` ${t("web.account.profile.delete.formerMemberSentence", { orgs: names })}`,
    );
  }
  const personalParts: ReactNode[] = [];
  if (personal) {
    if (personal.spaces > 0) {
      const label = t("web.account.profile.delete.personalSpaces", {
        count: personal.spaces,
      });
      personalParts.push(
        exportHref ? (
          <Fragment key="personal-spaces">
            {label}{" "}
            <Link
              href={exportHref}
              onClick={(event) => {
                onFollow(event, exportHref);
              }}
            >
              {t("web.account.profile.delete.exportSpaces")}
            </Link>
          </Fragment>
        ) : (
          label
        ),
      );
    }
    if (personal.goals > 0) {
      personalParts.push(
        t("web.account.profile.delete.personalGoalsCount", {
          count: personal.goals,
        }),
      );
    }
    if (personal.files > 0) {
      personalParts.push(
        t("web.account.profile.delete.personalFilesCount", {
          count: personal.files,
        }),
      );
    }
    if (personal.agents > 0) {
      personalParts.push(
        t("web.account.profile.delete.personalAgentsCount", {
          count: personal.agents,
        }),
      );
    }
    if (personal.tokens > 0) {
      personalParts.push(
        t("web.account.profile.delete.personalTokensCount", {
          count: personal.tokens,
        }),
      );
    }
    if (includeWebhooks && (personal.webhooks ?? 0) > 0) {
      personalParts.push(
        t("web.account.profile.delete.personalWebhooksCount", {
          count: personal.webhooks ?? 0,
        }),
      );
    }
  }
  if (personalParts.length > 0) {
    parts.push(
      <Fragment key="personal">
        {" "}
        {personalParts.map((item, index) => (
          <Fragment key={index}>
            {index > 0 && ", "}
            {item}
          </Fragment>
        ))}
        .
      </Fragment>,
    );
  }
  if (agents > 0) {
    parts.push(
      ` ${t("web.account.profile.delete.agentsStop", { count: agents })}`,
    );
  }
  const counts: string[] = [];
  if (tasksCanceled > 0) {
    counts.push(
      t("web.account.profile.delete.tasksCanceledClause", {
        count: tasksCanceled,
      }),
    );
  }
  if (plannedTasks > 0) {
    counts.push(
      t("web.account.profile.delete.plannedTasksClause", {
        count: plannedTasks,
      }),
    );
  }
  if (goalsReleased > 0) {
    counts.push(
      t("web.account.profile.delete.goalsReleasedClause", {
        count: goalsReleased,
      }),
    );
  }
  if (withdrawn > 0) {
    counts.push(
      t("web.account.profile.delete.requestsWithdrawnClause", {
        count: withdrawn,
      }),
    );
  }
  if (unassigned > 0) {
    counts.push(
      t("web.account.profile.delete.unassignedClause", { count: unassigned }),
    );
  }
  if (signIns > 0) {
    counts.push(
      t("web.account.profile.delete.signInsEndClause", { count: signIns }),
    );
  }
  if (cliSignIns > 0) {
    counts.push(
      t("web.account.profile.delete.cliSignInsEndClause", {
        count: cliSignIns,
      }),
    );
  }
  if (tokens > 0) {
    counts.push(
      t("web.account.profile.delete.tokensEndClause", { count: tokens }),
    );
  }
  if (counts.length > 0) {
    parts.push(` ${counts.join(", ")}.`);
  }
  return parts;
}

export function deletionConfirmation(t: Translate, deletion: DeleteAccount) {
  const byUsername = deletion.by === "username";
  return {
    confirmationText: deletion.confirmation,
    normalizeValue: (value: string) =>
      normalizeConfirmationValue(value, deletion.by),
    confirmationLabel: t(
      byUsername
        ? "web.account.profile.delete.confirmUsernameLabel"
        : "web.account.profile.delete.confirmLabel",
    ),
    required: true,
    confirmationDescription: deletion.confirmation,
    mismatchMessage: t(
      byUsername
        ? "web.account.profile.delete.mismatchUsername"
        : "web.account.profile.delete.mismatch",
    ),
    blockedLabel: t(
      byUsername
        ? "web.account.profile.delete.blockedUsername"
        : "web.account.profile.delete.blocked",
    ),
    inputMode: byUsername ? undefined : ("email" as const),
  };
}
