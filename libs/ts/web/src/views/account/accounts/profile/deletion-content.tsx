import { Link } from "@lorebay/ui/link";
import type { Translate } from "@lorebay/ui/messages";
import { Notice } from "@lorebay/ui/notice";
import type { MouseEvent, ReactNode } from "react";
import { basedRouteHref } from "../../../../shell/route-navigation";
import {
  PassesOn,
  type AlsoEndsRow,
  type PassesOnRow,
} from "../../../../shell/passes-on";
import { routePath } from "../../../../routes";
import {
  normalizeConfirmationValue,
  type DeleteAccount,
  type DeletionRefusalOrg,
} from "./model";

export function deletionAlwaysVisible(
  t: Translate,
  deletion: DeleteAccount,
  includeWebhooks: boolean,
  exportHref: string | undefined,
  onFollow: (event: MouseEvent<HTMLAnchorElement>, href: string) => void,
  webBase: string,
  refusal?: string,
  refusalOrgs?: readonly DeletionRefusalOrg[],
  headingLevel: "h2" | "h3" = "h3",
) {
  const hostLines = deletion.lines ?? [];
  const rows = deletionPassesOnRows(deletion);
  const alsoEnds = deletionAlsoEndsRows(
    t,
    deletion,
    includeWebhooks,
    exportHref,
    onFollow,
  );
  if (
    !refusal &&
    hostLines.length === 0 &&
    rows.length === 0 &&
    alsoEnds.length === 0
  ) {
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
                const route = org.only_member
                  ? "namespace_settings"
                  : "members";
                const params = { namespace: org.slug };
                const href =
                  basedRouteHref(webBase, route, params) ??
                  routePath(route, params);
                const label = t(
                  org.only_member
                    ? "web.account.profile.delete.settingsLabel"
                    : "web.account.profile.delete.membersLabel",
                  { name: org.name },
                );
                return (
                  <li key={org.id}>
                    <Link
                      href={href}
                      aria-label={label}
                      onClick={(event) => {
                        onFollow(event, href);
                      }}
                    >
                      <bdi>{org.name}</bdi>:{" "}
                      {t(
                        org.only_member
                          ? "web.account.profile.delete.settings"
                          : "web.account.profile.delete.members",
                      )}
                    </Link>
                    {org.only_member && (
                      <p>{t("web.account.profile.delete.deleteOrgFirst")}</p>
                    )}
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
      <PassesOn rows={rows} alsoEnds={alsoEnds} headingLevel={headingLevel} />
    </>
  );
}

export function deletionPassesOnRows(deletion: DeleteAccount): PassesOnRow[] {
  const rows: PassesOnRow[] = [];
  let requests = 0;
  const requestRecipients = new Map<
    string,
    { id: string; name: string; username?: string }
  >();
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
      if (group.recipient) {
        requests += group.count;
        if (!requestRecipients.has(group.recipient.id)) {
          requestRecipients.set(group.recipient.id, {
            id: group.recipient.id,
            name: group.recipient.name,
            username: group.recipient.username,
          });
        }
      }
    }
  }
  if (requests > 0) {
    rows.push({
      kind: "requests",
      id: "requests",
      count: requests,
      recipients: [...requestRecipients.values()],
    });
  }
  return rows;
}

export function deletionAlsoEndsRows(
  t: Translate,
  deletion: DeleteAccount,
  includeWebhooks: boolean,
  exportHref: string | undefined,
  onFollow: (
    event: MouseEvent<HTMLAnchorElement>,
    href: string,
  ) => void = () => {},
): AlsoEndsRow[] {
  const personal = deletion.personal;
  let plannedTasks = 0;
  let goalsReleased = 0;
  let withdrawn = 0;
  let unassigned = 0;
  let signIns = 0;
  let cliSignIns = 0;
  let tokens = 0;

  for (const org of deletion.organizations) {
    signIns += org.signIns;
    cliSignIns += org.cliSignIns ?? 0;
    tokens += org.tokens;
    for (const agent of org.agents) {
      plannedTasks += agent.plannedTasksReturned;
      goalsReleased += agent.goalsReleased;
      withdrawn += agent.requests;
    }
    if (org.privateWork && org.privateWork.spaces > 0) {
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

  const rows: AlsoEndsRow[] = [];
  if (personal) {
    if (personal.spaces > 0) {
      const label = t("web.account.profile.delete.personalSpacesLabel");
      rows.push({
        id: "personal-spaces",
        label: exportHref ? (
          <span>
            {label}{" "}
            <Link
              href={exportHref}
              onClick={(event) => {
                onFollow(event, exportHref);
              }}
            >
              {t("web.account.profile.delete.exportSpaces")}
            </Link>
          </span>
        ) : (
          label
        ),
        value: String(personal.spaces),
      });
    }
    if (personal.goals > 0) {
      rows.push({
        id: "personal-goals",
        label: t("web.account.profile.delete.personalGoalsLabel"),
        value: String(personal.goals),
      });
    }
    if (personal.files > 0) {
      rows.push({
        id: "personal-files",
        label: t("web.account.profile.delete.personalFilesLabel"),
        value: String(personal.files),
      });
    }
    if (personal.agents > 0) {
      rows.push({
        id: "personal-agents",
        label: t("web.account.profile.delete.personalAgentsLabel"),
        value: String(personal.agents),
      });
    }
    if (personal.tokens > 0) {
      rows.push({
        id: "personal-tokens",
        label: t("web.account.profile.delete.personalTokensLabel"),
        value: String(personal.tokens),
      });
    }
    if (includeWebhooks && (personal.webhooks ?? 0) > 0) {
      rows.push({
        id: "personal-webhooks",
        label: t("web.account.profile.delete.personalWebhooksLabel"),
        value: String(personal.webhooks ?? 0),
      });
    }
  }
  if (plannedTasks > 0) {
    rows.push({
      id: "planned-tasks",
      label: t("web.account.profile.delete.plannedTasksLabel"),
      value: String(plannedTasks),
    });
  }
  if (goalsReleased > 0) {
    rows.push({
      id: "goals-released",
      label: t("web.account.profile.delete.goalsReleasedLabel"),
      value: String(goalsReleased),
    });
  }
  if (withdrawn > 0) {
    rows.push({
      id: "requests-withdrawn",
      label: t("web.account.profile.delete.requestsWithdrawnLabel"),
      value: String(withdrawn),
    });
  }
  if (unassigned > 0) {
    rows.push({
      id: "unassigned-requests",
      label: t("web.account.profile.delete.unassignedLabel"),
      value: String(unassigned),
    });
  }
  if (signIns > 0) {
    rows.push({
      id: "tool-sign-ins",
      label: t("web.account.profile.delete.toolSignInsLabel"),
      value: String(signIns),
    });
  }
  if (cliSignIns > 0) {
    rows.push({
      id: "cli-sign-ins",
      label: t("web.account.profile.delete.cliSignInsLabel"),
      value: String(cliSignIns),
    });
  }
  if (tokens > 0) {
    rows.push({
      id: "tokens",
      label: t("web.account.profile.delete.tokensLabel"),
      value: String(tokens),
    });
  }
  return rows;
}

export function deletionSummaryLine(
  t: Translate,
  deletion: DeleteAccount,
): ReactNode {
  let agents = 0;
  let tasksCanceled = 0;
  for (const org of deletion.organizations) {
    agents += org.agents.length;
    for (const agent of org.agents) tasksCanceled += agent.tasksCanceled;
    if (org.privateWork && org.privateWork.spaces > 0) {
      tasksCanceled += org.privateWork.tasksCanceled;
    }
  }
  const parts: string[] = [t("web.account.profile.delete.timingSentence")];
  const formerOrgs = deletion.organizations.filter(
    (org) => org.staysAsFormerMember,
  );
  if (formerOrgs.length > 0) {
    const names = formerOrgs.map((org) => `\u2068${org.name}\u2069`).join(", ");
    parts.push(
      t("web.account.profile.delete.formerMemberSentence", { orgs: names }),
    );
  }
  if (agents > 0 && tasksCanceled > 0) {
    parts.push(
      t("web.account.profile.delete.agentsStopAndTasks", {
        count: agents,
        tasks: tasksCanceled,
      }),
    );
  } else if (agents > 0) {
    parts.push(t("web.account.profile.delete.agentsStop", { count: agents }));
  } else if (tasksCanceled > 0) {
    parts.push(
      t("web.account.profile.delete.tasksCanceledOnly", {
        count: tasksCanceled,
      }),
    );
  }
  return parts.join(" ");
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
    confirmOnEnter: true,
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
