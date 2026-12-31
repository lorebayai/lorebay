import { Link } from "@lorebay/ui/link";
import type { Translate } from "@lorebay/ui/messages";
import { Notice } from "@lorebay/ui/notice";
import type { MouseEvent } from "react";
import type { Formats } from "@lorebay/ui/format";
import { basedRouteHref } from "../../../../shell/route-navigation";
import {
  groupChangeRecipients,
  type ChangeSummaryItem,
  type ChangeSummaryPerson,
  type ChangeSummaryProps,
} from "@lorebay/ui/change-summary";
import {
  changeAccessLine,
  changeStops,
  sumChangeWork,
  visiblePrivateAccess,
} from "../../../../shell/change-summary-facts";
import { routePath } from "../../../../routes";
import {
  normalizeConfirmationValue,
  type DeleteAccount,
  type DeletionRefusalOrg,
} from "./model";
import styles from "./deletion-content.module.css";

export function deletionRequiredContent(
  t: Translate,
  deletion: DeleteAccount,
  onFollow: (event: MouseEvent<HTMLAnchorElement>, href: string) => void,
  webBase: string,
  refusal?: string,
  refusalOrgs?: readonly DeletionRefusalOrg[],
) {
  const hostLines = deletion.lines ?? [];
  if (!refusal && hostLines.length === 0) return undefined;
  return (
    <>
      {refusal && (
        <div className={styles.refusal}>
          <Notice role="alert" tone="danger">
            {refusal}
          </Notice>
          {refusalOrgs && refusalOrgs.length > 0 && (
            <ul className={styles.organizations} role="list">
              {refusalOrgs.map((org) => {
                const route = org.only_member
                  ? "namespace_settings"
                  : "members";
                const params = { namespace: org.slug };
                const href =
                  basedRouteHref(webBase, route, params) ??
                  routePath(route, params);
                return (
                  <li key={org.id} className={styles.organization}>
                    <Link
                      href={href}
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
                      <p className={styles.instruction}>
                        {t("web.account.profile.delete.deleteOrgFirst")}
                      </p>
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
    </>
  );
}

function* deletionRecipients(
  t: Translate,
  organizations: DeleteAccount["organizations"],
): Iterable<[ChangeSummaryPerson, ChangeSummaryItem]> {
  for (const org of organizations) {
    const person = (owner: { id: string; name: string; username: string }) => ({
      ...owner,
      id: `${org.id}:${owner.id}`,
      organization: org.name,
    });
    for (const space of org.spaceOwners ?? []) {
      for (const owner of space.owners) {
        yield [
          person(owner),
          {
            id: `${org.id}:space:${space.spaceId}`,
            kind: "space",
            spaceId: space.spaceId,
            label: space.spaceName,
            isPrivate: space.private,
            gainsAccess:
              space.private && space.gainingOwnerIds.includes(owner.id),
          },
        ];
      }
    }
    for (const goal of org.passingGoals ?? []) {
      yield [
        person(goal.recipient),
        {
          id: `${org.id}:goal:${goal.spaceId}:${goal.goalId}`,
          kind: "goal",
          spaceId: goal.spaceId,
          label: goal.title,
          spaceName: goal.spaceName,
        },
      ];
    }
    for (const group of org.passingRequests ?? []) {
      if (!group.recipient || group.count === 0) continue;
      yield [
        person(group.recipient),
        {
          id: `${org.id}:requests:${group.spaceId ?? "outside"}`,
          kind: "requests",
          spaceId: group.spaceId ?? undefined,
          label: t("web.account.profile.delete.passingRequests", {
            count: group.count,
          }),
          spaceName: group.spaceName ?? undefined,
        },
      ];
    }
  }
}

export function deletionChangeSummary(
  t: Translate,
  format: Formats,
  deletion: DeleteAccount,
  {
    includeWebhooks = false,
    exportHref,
    onFollow,
  }: {
    includeWebhooks?: boolean;
    exportHref?: string;
    onFollow?: (event: MouseEvent<HTMLAnchorElement>, href: string) => void;
  },
) {
  const { organizations, personal } = deletion;
  const recipients = groupChangeRecipients(
    deletionRecipients(t, organizations),
  );
  const agents = organizations.flatMap((org) =>
    org.agents.map((agent) => ({
      ...agent,
      id: `${org.id}:${agent.id}`,
      requestsWithdrawn: agent.requests,
    })),
  );
  const otherWork = sumChangeWork(
    organizations.flatMap((org) => [
      org.privateWork ?? {},
      { requestsWithdrawn: sumCounts(org.withdrawnRequests) },
    ]),
  );
  const unassigned = organizations.reduce(
    (sum, org) =>
      sum + sumCounts(org.passingRequests?.filter((group) => !group.recipient)),
    0,
  );
  const accessLine = changeAccessLine(t, format, {
    signIns: organizations.reduce((sum, org) => sum + org.signIns, 0),
    cliSignIns: organizations.reduce(
      (sum, org) => sum + (org.cliSignIns ?? 0),
      0,
    ),
    tokens: organizations.reduce(
      (sum, org) => sum + org.tokens,
      personal?.tokens ?? 0,
    ),
    webhooks: includeWebhooks ? personal?.webhooks : undefined,
  });
  const summaryCounts =
    unassigned > 0
      ? [t("web.account.profile.delete.unassigned", { count: unassigned })]
      : [];
  const personalCounts = [
    [personal?.spaces ?? 0, "web.account.profile.delete.personalSpaces"],
    [personal?.goals ?? 0, "web.account.profile.delete.personalGoals"],
    [personal?.files ?? 0, "web.account.profile.delete.personalFiles"],
    [personal?.agents ?? 0, "web.account.profile.delete.personalAgents"],
  ] as const;
  const personalLosses = personalCounts.flatMap(([count, key]) =>
    count ? [t(key, { count })] : [],
  );
  const stops = changeStops(t, agents, otherWork, summaryCounts, accessLine);
  const summary: ChangeSummaryProps = {
    passesOn: { recipients },
    stops,
    goneForGood: {
      text: t("web.account.profile.delete.gone", {
        items: format.list(personalLosses, "and"),
        count: personalLosses.length,
      }),
      action:
        personal?.spaces && exportHref ? (
          <Link
            href={exportHref}
            onClick={(event) => onFollow?.(event, exportHref)}
          >
            {t("web.account.profile.delete.exportSpaces")}
          </Link>
        ) : undefined,
    },
    stays: organizations.some((org) => org.staysAsFormerMember)
      ? t("web.account.profile.delete.stays")
      : undefined,
  };
  return {
    summary,
    newlyReadable: visiblePrivateAccess(recipients),
    agents,
    totalCounts: stops.totalCounts,
    phoneCounts: stops.phoneCounts,
  };
}

function sumCounts(groups: readonly { count: number }[] = []) {
  return groups.reduce((sum, item) => sum + item.count, 0);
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
