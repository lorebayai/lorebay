import { Button } from "@lorebay/ui/button";
import { Link } from "@lorebay/ui/link";
import type { Translate } from "@lorebay/ui/messages";
import type { Formats } from "@lorebay/ui/format";
import {
  groupChangeRecipients,
  type ChangeSummaryItem,
  type ChangeSummaryPerson,
} from "@lorebay/ui/change-summary";
import {
  buildImpactSummaryModel,
  departureHref,
  sumChangeWork,
} from "../../../../shell/change-summary-facts";
import { basedRouteHref } from "../../../../shell/route-navigation";
import { routePath } from "../../../../routes";
import {
  normalizeConfirmationValue,
  type DeleteAccount,
  type DeletionRefusalOrg,
  type ProfileAccount,
} from "./model";
import styles from "./deletion-content.module.css";

function organizationAction(
  t: Translate,
  org: DeletionRefusalOrg,
  webBase: string,
  primary = false,
) {
  const route = org.only_member ? "namespace_settings" : "members";
  const params = { namespace: org.slug };
  const href =
    basedRouteHref(webBase, route, params) ?? routePath(route, params);
  return (
    <Button
      className={
        !primary && org.only_member ? styles.deleteOrganization : undefined
      }
      size={primary ? "answer" : "md"}
      variant={primary ? "primary" : "secondary"}
      render={<a href={href} target="_blank" rel="noopener noreferrer" />}
    >
      {t(
        org.only_member
          ? "web.account.profile.delete.deleteOrganization"
          : "web.account.profile.delete.chooseOwner",
      )}
    </Button>
  );
}

export function deletionWaiting(
  t: Translate,
  refusal: string,
  orgs: readonly DeletionRefusalOrg[],
  webBase: string,
) {
  const only = orgs.length === 1 ? orgs[0] : undefined;
  if (only) {
    return {
      title: t(
        only.only_member
          ? "web.account.profile.delete.organizationFirst"
          : "web.account.profile.delete.ownerFirst",
        { organization: `\u2068${only.name}\u2069` },
      ),
      detail: t(
        only.only_member
          ? "web.account.profile.delete.organizationFirstDetail"
          : "web.account.profile.delete.ownerFirstDetail",
      ),
      primaryAction: organizationAction(t, only, webBase, true),
      rows: undefined,
    };
  }
  if (orgs.length > 0) {
    return {
      title: t("web.account.profile.delete.settleFirst", {
        count: orgs.length,
      }),
      detail: t("web.account.profile.delete.settleDetail"),
      rows: (
        <ul className={styles.organizations}>
          {orgs.map((org) => (
            <li key={org.id} className={styles.organization}>
              <div>
                <strong>
                  <bdi>{org.name}</bdi>
                </strong>
                <p>
                  {t(
                    org.only_member
                      ? "web.account.profile.delete.onlyMember"
                      : "web.account.profile.delete.needsOwner",
                  )}
                </p>
              </div>
              {organizationAction(t, org, webBase)}
            </li>
          ))}
        </ul>
      ),
    };
  }
  return {
    title: t("web.account.profile.delete.title"),
    detail: refusal,
    rows: undefined,
  };
}

function* deletionRecipients(
  t: Translate,
  organizations: DeleteAccount["organizations"],
  webBase: string,
  viewerId: string,
  account: Pick<ProfileAccount, "name" | "photo"> | undefined,
): Iterable<[ChangeSummaryPerson, ChangeSummaryItem]> {
  for (const org of organizations) {
    const person = (owner: { id: string; name: string; username: string }) => ({
      ...owner,
      id: `${org.id}:${owner.id}`,
      organization: organizations.length > 1 ? org.name : undefined,
      ...(account && owner.id === viewerId
        ? { photo: account.photo, isYou: true }
        : {}),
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
            href: departureHref(webBase, org.slug, space.spaceSlug),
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
          href: departureHref(webBase, org.slug, goal.spaceSlug, {
            kind: "goal",
            key: goal.key,
          }),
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
          count: group.count,
          spaceId: group.spaceId ?? undefined,
          label: t("web.account.profile.delete.openRequests"),
          spaceName: group.spaceName ?? undefined,
          href: departureHref(webBase, org.slug, group.spaceSlug),
        },
      ];
    }
  }
}

export function deletionImpact(
  t: Translate,
  format: Formats,
  deletion: DeleteAccount,
  {
    webBase,
    exportHref,
    account,
    viewerId,
  }: {
    webBase: string;
    exportHref?: string;
    account?: Pick<ProfileAccount, "name" | "photo">;
    viewerId: string;
  },
) {
  const { organizations, personal } = deletion;
  const unassigned = organizations.flatMap((org) =>
    (org.passingRequests ?? [])
      .filter(({ recipient }) => !recipient)
      .map((group) => ({ ...group, orgId: org.id, namespace: org.slug })),
  );
  const model = buildImpactSummaryModel(t, format, {
    webBase,
    agents: organizations.flatMap((org) =>
      org.agents.map((agent) => ({
        ...agent,
        namespace: org.slug,
        requestsWithdrawn: agent.requests,
      })),
    ),
    recipients: groupChangeRecipients(
      deletionRecipients(t, organizations, webBase, viewerId, account),
    ),
    privateWork: sumChangeWork(
      organizations.flatMap((org) => org.privateWork ?? []),
    ),
    withdrawals: organizations.flatMap((org) =>
      (org.withdrawnRequests ?? []).map((group) => ({
        ...group,
        namespace: org.slug,
      })),
    ),
    unassigned: unassigned.reduce((sum, group) => sum + group.count, 0),
    unassignedRows: unassigned.map((group) => ({
      id: `${group.orgId}:${group.spaceId ?? "outside"}`,
      label: group.spaceName ?? t("web.account.profile.delete.openRequests"),
      count: group.count,
      href: departureHref(webBase, group.namespace, group.spaceSlug),
    })),
    personalAgents: personal?.agents,
    spaces: personal && {
      count: personal.spaces,
      rows: (personal.spaceNames ?? []).map((space) => ({
        id: space.id,
        label: space.name,
        href: departureHref(webBase, deletion.username, space.slug),
      })),
    },
  });
  return {
    ...model,
    figureAside:
      personal?.spaces && exportHref
        ? (open: string | undefined) => (
            <Link
              className={styles.exportLink}
              href={exportHref}
              target="_blank"
              rel="noopener noreferrer"
            >
              {t(
                open === "spaces"
                  ? "web.account.profile.delete.exportOpen"
                  : "web.account.profile.delete.exportFirst",
              )}
            </Link>
          )
        : undefined,
  };
}

export function deletionConfirmation(t: Translate, deletion: DeleteAccount) {
  const byUsername = deletion.by === "username";
  return {
    confirmationText: deletion.confirmation,
    normalizeValue: (value: string) =>
      normalizeConfirmationValue(value, deletion.by),
    confirmationLabel: t("web.account.profile.delete.typeTarget", {
      target: `\u2068${deletion.confirmation}\u2069`,
    }),
    required: true,
    confirmOnEnter: true,
    mismatchMessage: t(
      byUsername
        ? "web.account.profile.delete.mismatchUsername"
        : "web.account.profile.delete.mismatch",
    ),
    blockedLabel: t(
      byUsername
        ? "web.account.profile.delete.typeUsernameFirst"
        : "web.account.profile.delete.typeEmailFirst",
    ),
    inputMode: byUsername ? undefined : ("email" as const),
  };
}
