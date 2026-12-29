import { AgentMark } from "@lorebay/ui/agent-mark";
import {
  type ConfirmDialogSection,
  type ConfirmDialogSummaryRow,
} from "@lorebay/ui/confirm-dialog";
import { Link } from "@lorebay/ui/link";
import type { Translate } from "@lorebay/ui/messages";
import { Notice } from "@lorebay/ui/notice";
import type { MouseEvent, ReactNode } from "react";
import { basedRouteHref } from "../../../../shell/route-navigation";
import { routePath } from "../../../../routes";
import {
  normalizeConfirmationValue,
  type DeleteAccount,
  type DeletionRefusalOrg,
} from "./model";

const isolate = (value: string) => `\u2068${value}\u2069`;

function agentEffectBuckets(
  t: Translate,
  label: string,
  counts: {
    tasksCanceled: number;
    plannedTasksReturned: number;
    goalsReleased: number;
    requests: number;
  },
  buckets: {
    canceled: string[];
    returned: string[];
    released: string[];
    withdrawn: string[];
  },
) {
  const push = (list: string[], work: string) => {
    list.push(
      t("web.account.profile.delete.agentWithWork", { agent: label, work }),
    );
  };
  if (counts.tasksCanceled > 0) {
    push(
      buckets.canceled,
      t("web.account.profile.delete.tasksCanceled", {
        count: counts.tasksCanceled,
      }),
    );
  }
  if (counts.plannedTasksReturned > 0) {
    push(
      buckets.returned,
      t("web.account.profile.delete.plannedTasksReturned", {
        count: counts.plannedTasksReturned,
      }),
    );
  }
  if (counts.goalsReleased > 0) {
    push(
      buckets.released,
      t("web.account.profile.delete.goalsReleased", {
        count: counts.goalsReleased,
      }),
    );
  }
  if (counts.requests > 0) {
    push(
      buckets.withdrawn,
      t("web.account.profile.delete.requestsWithdrawn", {
        count: counts.requests,
      }),
    );
  }
}

interface OwnerPromotion {
  owner: { id: string; name: string; username?: string };
  spaces: Array<{
    spaceId: string;
    spaceName: string;
    isPrivate: boolean;
    gainsAccess: boolean;
  }>;
}

function ownerPromotionsById(deletion: DeleteAccount): OwnerPromotion[] {
  const byId = new Map<string, OwnerPromotion>();
  for (const space of orgSpaceOwners(deletion)) {
    const gainingSet = new Set(space.private ? space.gainingOwnerIds : []);
    for (const owner of space.owners) {
      const entry = byId.get(owner.id) ?? { owner, spaces: [] };
      entry.spaces.push({
        spaceId: space.spaceId,
        spaceName: space.spaceName,
        isPrivate: space.private,
        gainsAccess: gainingSet.has(owner.id),
      });
      byId.set(owner.id, entry);
    }
  }
  return [...byId.values()];
}

export function hasPersonalData(personal: DeleteAccount["personal"]): boolean {
  if (!personal) return false;
  return (
    personal.spaces > 0 ||
    personal.goals > 0 ||
    personal.files > 0 ||
    personal.agents > 0 ||
    personal.tokens > 0 ||
    (personal.webhooks ?? 0) > 0
  );
}

export function deletionAlwaysVisible(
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
        <div>
          <Notice role="alert" tone="danger">
            {refusal}
          </Notice>
          {refusalOrgs && refusalOrgs.length > 0 && (
            <dl>
              {refusalOrgs.map((org) => {
                const membersHref =
                  basedRouteHref(webBase, "members", {
                    namespace: org.slug,
                  }) ?? routePath("members", { namespace: org.slug });
                return (
                  <div key={org.id}>
                    <dt>
                      <bdi dir="auto">{org.name}</bdi>
                    </dt>
                    <dd>
                      <Link
                        href={membersHref}
                        aria-label={t(
                          "web.account.profile.delete.membersLabel",
                          { name: isolate(org.name) },
                        )}
                        onClick={(event) => {
                          onFollow(event, membersHref);
                        }}
                      >
                        {t("web.account.profile.delete.members")}
                      </Link>
                    </dd>
                  </div>
                );
              })}
            </dl>
          )}
        </div>
      )}
      {hostLines.length > 0 && (
        <section>
          <h3>{t("web.account.profile.delete.hostHeading")}</h3>
          <ul>
            {hostLines.map((line, index) => (
              <li key={index}>{line}</li>
            ))}
          </ul>
        </section>
      )}
    </>
  );
}

function orgSpaceOwners(deletion: DeleteAccount) {
  return deletion.organizations.flatMap((org) => org.spaceOwners ?? []);
}

function deletionNameResolver(deletion: DeleteAccount) {
  const nameIds = new Map<string, Set<string>>();
  const track = (name: string, id: string) => {
    const ids = nameIds.get(name) ?? new Set<string>();
    ids.add(id);
    nameIds.set(name, ids);
  };
  for (const org of deletion.organizations) {
    for (const space of org.spaceOwners ?? []) {
      for (const owner of space.owners) track(owner.name, owner.id);
    }
    for (const goal of org.passingGoals ?? []) {
      track(goal.recipient.name, goal.recipient.id);
    }
    for (const group of org.passingRequests ?? []) {
      if (group.recipient) track(group.recipient.name, group.recipient.id);
    }
  }
  return (person: { id: string; name: string; username?: string }) => {
    const collides = (nameIds.get(person.name)?.size ?? 0) > 1;
    return collides && person.username
      ? `${person.name} (@${person.username})`
      : person.name;
  };
}

function workTotals(deletion: DeleteAccount) {
  let canceled = 0;
  let withdrawn = 0;
  let passingRequests = 0;
  let unassignedRequests = 0;
  const passingRequestRecipientIds = new Set<string>();
  for (const org of deletion.organizations) {
    for (const agent of org.agents) {
      canceled += agent.tasksCanceled;
      withdrawn += agent.requests;
    }
    canceled += org.privateWork?.tasksCanceled ?? 0;
    withdrawn += org.privateWork?.requestsWithdrawn ?? 0;
    for (const group of org.withdrawnRequests ?? []) {
      withdrawn += group.count;
    }
    for (const group of org.passingRequests ?? []) {
      if (group.recipient) {
        passingRequests += group.count;
        passingRequestRecipientIds.add(group.recipient.id);
      } else {
        unassignedRequests += group.count;
      }
    }
  }
  return {
    canceled,
    withdrawn,
    passingRequests,
    unassignedRequests,
    passingRequestRecipientIds,
  };
}

export function deletionPhoneSummary(
  t: Translate,
  deletion: DeleteAccount,
): string {
  const resolveName = deletionNameResolver(deletion);
  const parts = [t("web.account.profile.delete.phoneSummary")];
  const promotions = ownerPromotionsById(deletion);
  const gaining = promotions.filter((p) => p.spaces.some((s) => s.gainsAccess));
  const existing = promotions.filter((p) =>
    p.spaces.some((s) => !s.gainsAccess),
  );
  const goals = deletion.organizations.flatMap((org) => org.passingGoals ?? []);
  const singleGaining =
    gaining.length === 1 && existing.length === 0 ? gaining[0] : undefined;
  const singleGoal = goals.length === 1 ? goals[0] : undefined;
  const combinedGoalAndGrant = Boolean(
    singleGaining &&
    singleGoal &&
    singleGaining.owner.id === singleGoal.recipient.id &&
    singleGaining.spaces.length === 1,
  );
  if (combinedGoalAndGrant && singleGaining && singleGoal) {
    const space = singleGaining.spaces[0];
    parts.push(
      t("web.account.profile.delete.phoneNewReaderAndGoal", {
        name: isolate(resolveName(singleGaining.owner)),
        space: isolate(space?.spaceName ?? singleGoal.spaceName),
        goal: isolate(singleGoal.title),
      }),
    );
  } else {
    if (gaining.length > 0) {
      const gainedSpaceIds = new Set(
        gaining.flatMap((p) =>
          p.spaces.filter((s) => s.gainsAccess).map((s) => s.spaceId),
        ),
      );
      const readerNames = gaining
        .map((p) => isolate(resolveName(p.owner)))
        .join(", ");
      if (gainedSpaceIds.size === 1) {
        const spaceName = isolate(
          gaining[0]?.spaces.find((s) => s.gainsAccess)?.spaceName ?? "",
        );
        parts.push(
          gaining.length === 1
            ? t("web.account.profile.delete.phoneNewReader", {
                name: readerNames,
                space: spaceName,
              })
            : t("web.account.profile.delete.phoneNewReaders", {
                names: readerNames,
                space: spaceName,
              }),
        );
      } else {
        parts.push(
          t("web.account.profile.delete.phoneNewReadersSpaces", {
            names: readerNames,
            count: gainedSpaceIds.size,
          }),
        );
      }
    }
    if (existing.length > 0) {
      const existingSpaceIds = new Set(
        existing.flatMap((p) =>
          p.spaces.filter((s) => !s.gainsAccess).map((s) => s.spaceId),
        ),
      );
      const names = existing
        .map((p) => isolate(resolveName(p.owner)))
        .join(", ");
      parts.push(
        t("web.account.profile.delete.phoneOwnerPromotions", {
          names,
          count: existingSpaceIds.size,
        }),
      );
    }
    if (singleGoal) {
      parts.push(
        t("web.account.profile.delete.phoneGoalPasses", {
          title: isolate(singleGoal.title),
          name: isolate(resolveName(singleGoal.recipient)),
        }),
      );
    } else if (goals.length > 1) {
      parts.push(
        t("web.account.profile.delete.phoneGoalsPass", { count: goals.length }),
      );
    }
  }
  const totals = workTotals(deletion);
  if (totals.canceled > 0) {
    parts.push(
      t("web.account.profile.delete.phoneTasksCanceled", {
        count: totals.canceled,
      }),
    );
  }
  if (totals.withdrawn > 0) {
    parts.push(
      t("web.account.profile.delete.phoneRequestsWithdrawn", {
        count: totals.withdrawn,
      }),
    );
  }
  if (totals.passingRequests > 0) {
    parts.push(
      t("web.account.profile.delete.phoneRequestsPass", {
        count: totals.passingRequests,
      }),
    );
  }
  if (totals.unassignedRequests > 0) {
    parts.push(
      t("web.account.profile.delete.phoneRequestsUnassigned", {
        count: totals.unassignedRequests,
      }),
    );
  }
  return parts.join(" ");
}

function personalSummaryRow(
  t: Translate,
  deletion: DeleteAccount,
  exportHref: string | undefined,
  onFollow: (event: MouseEvent<HTMLAnchorElement>, href: string) => void,
): ConfirmDialogSummaryRow | undefined {
  const personal = deletion.personal;
  if (!personal || !hasPersonalData(personal)) return undefined;
  const parts: string[] = [];
  if (personal.spaces > 0) {
    parts.push(
      t("web.account.profile.delete.personalSpacesCount", {
        count: personal.spaces,
      }),
    );
  }
  if (personal.goals > 0) {
    parts.push(
      t("web.account.profile.delete.personalGoalsCount", {
        count: personal.goals,
      }),
    );
  }
  if (personal.files > 0) {
    parts.push(
      t("web.account.profile.delete.personalFilesCount", {
        count: personal.files,
      }),
    );
  }
  if (personal.agents > 0) {
    parts.push(
      t("web.account.profile.delete.personalAgentsCount", {
        count: personal.agents,
      }),
    );
  }
  if (personal.tokens > 0) {
    parts.push(
      t("web.account.profile.delete.personalTokensCount", {
        count: personal.tokens,
      }),
    );
  }
  if ((personal.webhooks ?? 0) > 0) {
    parts.push(
      t("web.account.profile.delete.personalWebhooksCount", {
        count: personal.webhooks ?? 0,
      }),
    );
  }
  const summaryText = parts.join(" · ");
  const showExport = Boolean(exportHref && personal.spaces > 0);
  return {
    id: "personal",
    label: t("web.account.profile.delete.personalData"),
    value:
      showExport && exportHref ? (
        <>
          <span>{summaryText}</span>{" "}
          <Link
            href={exportHref}
            onClick={(event) => {
              onFollow(event, exportHref);
            }}
          >
            {t("web.account.profile.delete.exportSpaces")}
          </Link>
        </>
      ) : (
        summaryText
      ),
  };
}

function ownershipSummaryRow(
  t: Translate,
  deletion: DeleteAccount,
  resolveName: (person: {
    id: string;
    name: string;
    username?: string;
  }) => string,
): ConfirmDialogSummaryRow | undefined {
  const allOwners = orgSpaceOwners(deletion);
  if (allOwners.length === 0) return undefined;
  const promotions = ownerPromotionsById(deletion);
  const gaining = promotions.filter((p) => p.spaces.some((s) => s.gainsAccess));
  const existing = promotions.filter((p) =>
    p.spaces.some((s) => !s.gainsAccess),
  );
  if (allOwners.length === 1 && allOwners[0]) {
    const space = allOwners[0];
    const gainingSet = new Set(space.private ? space.gainingOwnerIds : []);
    const label = space.private
      ? t("web.account.profile.delete.privateSpaceLabel", {
          space: isolate(space.spaceName),
        })
      : isolate(space.spaceName);
    const onlyOwner = space.owners[0];
    if (space.owners.length === 1 && onlyOwner) {
      return {
        id: "space-owners",
        label,
        value: gainingSet.has(onlyOwner.id)
          ? t("web.account.profile.delete.ownerCanRead", {
              name: isolate(resolveName(onlyOwner)),
            })
          : t("web.account.profile.delete.newOwner", {
              name: isolate(resolveName(onlyOwner)),
            }),
      };
    }
    const allNames = space.owners.map((owner) => {
      const name = isolate(resolveName(owner));
      return gainingSet.has(owner.id)
        ? t("web.account.profile.delete.gainsReadAccess", { name })
        : name;
    });
    return {
      id: "space-owners",
      label,
      value: t("web.account.profile.delete.ownersBecome", {
        names: allNames.join(", "),
      }),
    };
  }
  const readerNames = gaining.map((p) => isolate(resolveName(p.owner)));
  const existingNames = existing.map((p) => isolate(resolveName(p.owner)));
  const readerValue =
    gaining.length === 1 && readerNames[0]
      ? t("web.account.profile.delete.ownerCanRead", { name: readerNames[0] })
      : t("web.account.profile.delete.ownersBecomeWithRead", {
          names: readerNames.join(", "),
        });
  const otherValue =
    existing.length === 1 && existingNames[0]
      ? t("web.account.profile.delete.newOwner", { name: existingNames[0] })
      : existingNames.join(", ");
  return {
    id: "space-owners",
    label: t("web.account.profile.delete.spacesNewOwners", {
      count: allOwners.length,
    }),
    value:
      readerNames.length > 0 && existingNames.length > 0
        ? t("web.account.profile.delete.newReadersPlusOthers", {
            names: readerNames.join(", "),
            others: otherValue,
          })
        : readerNames.length > 0
          ? readerValue
          : existingNames.length === 1 && existingNames[0]
            ? t("web.account.profile.delete.newOwner", {
                name: existingNames[0],
              })
            : existingNames.length > 1
              ? t("web.account.profile.delete.ownersBecome", {
                  names: existingNames.join(", "),
                })
              : t("web.account.profile.delete.multipleRecipients"),
  };
}

function workSummaryRow(
  t: Translate,
  deletion: DeleteAccount,
):
  | {
      row: ConfirmDialogSummaryRow;
      labelText: string;
      passingRequestRecipientIds: Set<string>;
      hasStops: boolean;
      hasPasses: boolean;
    }
  | undefined {
  const {
    canceled,
    withdrawn,
    passingRequests,
    unassignedRequests,
    passingRequestRecipientIds,
  } = workTotals(deletion);
  const parts: string[] = [];
  if (canceled > 0) {
    parts.push(
      t("web.account.profile.delete.tasksCanceledRow", { count: canceled }),
    );
  }
  if (withdrawn > 0) {
    parts.push(
      t("web.account.profile.delete.withdrawnRequestsRow", {
        count: withdrawn,
      }),
    );
  }
  if (passingRequests > 0) {
    parts.push(
      t("web.account.profile.delete.passingRequestsRow", {
        count: passingRequests,
      }),
    );
  }
  if (unassignedRequests > 0) {
    parts.push(
      t("web.account.profile.delete.unassignedRequestsRow", {
        count: unassignedRequests,
      }),
    );
  }
  if (parts.length === 0) return undefined;
  const hasStops = canceled > 0 || withdrawn > 0;
  const hasPasses = passingRequests > 0;
  const labelText = parts.join(" · ");
  const value =
    hasStops && hasPasses
      ? t("web.account.profile.delete.stopsAndPassesRow")
      : hasPasses
        ? t("web.account.profile.delete.passesRow")
        : hasStops && unassignedRequests === 0
          ? canceled > 0 && withdrawn === 0
            ? t("web.account.profile.delete.agentsDisconnect")
            : t("web.account.profile.delete.stopsRow")
          : unassignedRequests > 0 && !hasStops
            ? t("web.account.profile.delete.passingNoRecipient")
            : t("web.account.profile.delete.multipleRecipients");
  return {
    labelText,
    passingRequestRecipientIds,
    hasStops,
    hasPasses,
    row: {
      id: "work-summary",
      label: labelText,
      value,
    },
  };
}

export function deletionSummaryRows(
  t: Translate,
  deletion: DeleteAccount,
  exportHref?: string,
  onFollow: (
    event: MouseEvent<HTMLAnchorElement>,
    href: string,
  ) => void = () => {},
): ConfirmDialogSummaryRow[] {
  const resolveName = deletionNameResolver(deletion);
  const rows: ConfirmDialogSummaryRow[] = [];
  const personalRow = personalSummaryRow(t, deletion, exportHref, onFollow);
  if (personalRow) rows.push(personalRow);
  const promotions = ownerPromotionsById(deletion);
  const gaining = promotions.filter((p) => p.spaces.some((s) => s.gainsAccess));
  const existing = promotions.filter((p) =>
    p.spaces.some((s) => !s.gainsAccess),
  );
  const passingGoals = deletion.organizations.flatMap(
    (org) => org.passingGoals ?? [],
  );
  const workRow = workSummaryRow(t, deletion);
  const singleGaining =
    gaining.length === 1 && existing.length === 0 ? gaining[0] : undefined;
  const singleGoal = passingGoals.length === 1 ? passingGoals[0] : undefined;
  const canCombineGoalAndGrant = Boolean(
    singleGaining &&
    singleGoal &&
    singleGaining.owner.id === singleGoal.recipient.id &&
    singleGaining.spaces.length === 1,
  );
  if (canCombineGoalAndGrant && singleGaining && singleGoal) {
    const space = singleGaining.spaces[0];
    rows.push({
      id: "owner-and-goal",
      label: t("web.account.profile.delete.ownerGoalLabel", {
        space: space?.isPrivate
          ? t("web.account.profile.delete.privateSpaceLabel", {
              space: isolate(space.spaceName),
            })
          : isolate(space?.spaceName ?? singleGoal.spaceName),
        title: isolate(singleGoal.title),
      }),
      value: t("web.account.profile.delete.ownerAndGoalSame", {
        name: isolate(resolveName(singleGaining.owner)),
      }),
    });
    if (workRow) rows.push(workRow.row);
    return rows;
  }
  const ownerRow = ownershipSummaryRow(t, deletion, resolveName);
  if (ownerRow) rows.push(ownerRow);
  const allOwners = orgSpaceOwners(deletion);
  const singleOwnerSpaceId =
    allOwners.length === 1 ? allOwners[0]?.spaceId : undefined;
  if (singleGoal) {
    const goal = singleGoal;
    const goalLabel =
      singleOwnerSpaceId && goal.spaceId === singleOwnerSpaceId
        ? t("web.account.profile.delete.passingGoalShort", {
            title: isolate(goal.title),
          })
        : t("web.account.profile.delete.passingGoalRow", {
            title: isolate(goal.title),
            space: isolate(goal.spaceName),
          });
    const goalRecipientName = isolate(resolveName(goal.recipient));
    if (rows.length < 2 || !workRow) {
      rows.push({
        id: "passing-goals",
        label: goalLabel,
        value: t("web.account.profile.delete.passingTo", {
          name: goalRecipientName,
        }),
      });
    } else {
      const sameRecipient =
        workRow.passingRequestRecipientIds.size === 0 ||
        (workRow.passingRequestRecipientIds.size === 1 &&
          workRow.passingRequestRecipientIds.has(goal.recipient.id));
      rows.push({
        id: "passing-and-work",
        label: `${goalLabel} · ${workRow.labelText}`,
        value: sameRecipient
          ? t("web.account.profile.delete.passingTo", {
              name: goalRecipientName,
            })
          : t("web.account.profile.delete.multipleRecipients"),
      });
      return rows;
    }
  } else if (passingGoals.length > 1) {
    const recipientIds = new Set(passingGoals.map((goal) => goal.recipient.id));
    const allRecipientIds = new Set([
      ...recipientIds,
      ...(workRow?.passingRequestRecipientIds ?? []),
    ]);
    const firstRecipient = passingGoals[0]
      ? isolate(resolveName(passingGoals[0].recipient))
      : undefined;
    const goalLabel = t("web.account.profile.delete.passingGoalsCount", {
      count: passingGoals.length,
    });
    if (rows.length < 2 || !workRow) {
      rows.push({
        id: "passing-goals",
        label: goalLabel,
        value:
          recipientIds.size === 1 && firstRecipient
            ? t("web.account.profile.delete.passingTo", {
                name: firstRecipient,
              })
            : t("web.account.profile.delete.multipleRecipients"),
      });
    } else {
      rows.push({
        id: "passing-and-work",
        label: `${goalLabel} · ${workRow.labelText}`,
        value:
          allRecipientIds.size === 1 && firstRecipient
            ? t("web.account.profile.delete.passingTo", {
                name: firstRecipient,
              })
            : t("web.account.profile.delete.multipleRecipients"),
      });
      return rows;
    }
  }
  if (workRow) rows.push(workRow.row);
  return rows;
}

export function deletionSections(
  t: Translate,
  deletion: DeleteAccount,
  includeWebhooks: boolean,
  exportHref: string | undefined,
  onFollow: (event: MouseEvent<HTMLAnchorElement>, href: string) => void,
): readonly ConfirmDialogSection[] {
  const resolveName = deletionNameResolver(deletion);
  const personal = deletion.personal;
  const plainSection = (
    id: string,
    heading: string,
    lines: readonly ReactNode[],
  ): ConfirmDialogSection => ({
    id,
    heading,
    contentStyle: "plain",
    content: lines.map((line, index) => (
      <p key={`${id}:${String(index)}`}>{line}</p>
    )),
  });
  const personalLines: ReactNode[] = [
    ...(personal
      ? [
          exportHref ? (
            <span key="spaces">
              {t("web.account.profile.delete.personalSpaces", {
                count: personal.spaces,
              })}{" "}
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
            t("web.account.profile.delete.personalSpaces", {
              count: personal.spaces,
            })
          ),
          t("web.account.profile.delete.personalGoalsDetail", {
            count: personal.goals,
          }),
          t("web.account.profile.delete.personalFilesDetail", {
            count: personal.files,
          }),
          t("web.account.profile.delete.personalAgentsDetail", {
            count: personal.agents,
          }),
          t("web.account.profile.delete.personalTokensDetail", {
            count: personal.tokens,
          }),
          ...(includeWebhooks && personal.webhooks !== undefined
            ? [
                t("web.account.profile.delete.personalWebhooksDetail", {
                  count: personal.webhooks,
                }),
              ]
            : []),
        ]
      : []),
    t("web.account.profile.delete.inboxAndSettings"),
  ];
  return [
    plainSection(
      "personal",
      t("web.account.profile.delete.goesHeading"),
      personalLines,
    ),
    ...deletion.organizations.flatMap(
      (organization): ConfirmDialogSection[] => {
        const orgName = isolate(organization.name);
        const disconnectLines: ReactNode[] = [
          t("web.account.profile.delete.orgAgents", {
            count: organization.agents.length,
          }),
          ...organization.agents.map((agent) => (
            <AgentMark
              variant="plain"
              key={agent.id}
              name={agent.name}
              harness={agent.harness}
              tone={agent.tone}
              nested
            />
          )),
        ];
        const endLines: string[] = [
          t("web.account.profile.delete.orgSignIns", {
            count: organization.signIns,
          }),
          ...(organization.cliSignIns && organization.cliSignIns > 0
            ? [
                t("web.account.profile.delete.orgCliSignIns", {
                  count: organization.cliSignIns,
                }),
              ]
            : []),
          t("web.account.profile.delete.orgTokens", {
            count: organization.tokens,
          }),
        ];
        const buckets = {
          canceled: [] as string[],
          returned: [] as string[],
          released: [] as string[],
          withdrawn: [] as string[],
        };
        for (const agent of organization.agents) {
          agentEffectBuckets(t, isolate(agent.name), agent, buckets);
        }
        if (organization.privateWork && organization.privateWork.spaces > 0) {
          agentEffectBuckets(
            t,
            t("web.account.profile.delete.inPrivateSpaces", {
              count: organization.privateWork.spaces,
            }),
            {
              tasksCanceled: organization.privateWork.tasksCanceled,
              plannedTasksReturned:
                organization.privateWork.plannedTasksReturned,
              goalsReleased: organization.privateWork.goalsReleased,
              requests: organization.privateWork.requestsWithdrawn,
            },
            buckets,
          );
        }
        for (const group of organization.withdrawnRequests ?? []) {
          buckets.withdrawn.push(
            group.spaceName
              ? t("web.account.profile.delete.withdrawnRequests", {
                  count: group.count,
                  space: isolate(group.spaceName),
                })
              : t("web.account.profile.delete.withdrawnRequestsOutside", {
                  count: group.count,
                }),
          );
        }
        const stayLines: string[] = [
          t("web.account.profile.delete.yourWork"),
          ...(organization.spaceOwners ?? []).map((space) => {
            const gaining = new Set(space.gainingOwnerIds);
            const ownerLabels = space.owners.map((owner) => {
              const name = isolate(resolveName(owner));
              return gaining.has(owner.id)
                ? t("web.account.profile.delete.gainsReadAccess", { name })
                : name;
            });
            const label = space.private
              ? t("web.account.profile.delete.privateSpaceLabel", {
                  space: isolate(space.spaceName),
                })
              : isolate(space.spaceName);
            const onlyOwner = ownerLabels[0];
            const value =
              ownerLabels.length === 1 && onlyOwner
                ? t("web.account.profile.delete.newOwner", { name: onlyOwner })
                : t("web.account.profile.delete.newOwners", {
                    names: ownerLabels.join(", "),
                  });
            return `${label}: ${value}`;
          }),
          ...(organization.passingGoals ?? []).map((goal) =>
            t("web.account.profile.delete.passingToLine", {
              item: t("web.account.profile.delete.passingGoalInSpace", {
                key: isolate(goal.key),
                title: isolate(goal.title),
                space: isolate(goal.spaceName),
              }),
              name: isolate(resolveName(goal.recipient)),
            }),
          ),
          ...(organization.passingRequests ?? []).map((group) =>
            t("web.account.profile.delete.passingToLine", {
              item: t("web.account.profile.delete.passingRequests", {
                count: group.count,
                space: isolate(group.spaceName ?? ""),
              }),
              name: group.recipient
                ? isolate(resolveName(group.recipient))
                : t("web.account.profile.delete.passingNoRecipient"),
            }),
          ),
        ];
        return [
          plainSection(
            `disconnects:${organization.id}`,
            t("web.account.profile.delete.disconnectsIn", { name: orgName }),
            disconnectLines,
          ),
          plainSection(
            `ends:${organization.id}`,
            t("web.account.profile.delete.endsIn", { name: orgName }),
            endLines,
          ),
          ...(buckets.canceled.length > 0
            ? [
                plainSection(
                  `canceled:${organization.id}`,
                  t("web.account.profile.delete.canceledIn", { name: orgName }),
                  buckets.canceled,
                ),
              ]
            : []),
          ...(buckets.returned.length > 0
            ? [
                plainSection(
                  `returned:${organization.id}`,
                  t("web.account.profile.delete.returnedIn", { name: orgName }),
                  buckets.returned,
                ),
              ]
            : []),
          ...(buckets.released.length > 0
            ? [
                plainSection(
                  `released:${organization.id}`,
                  t("web.account.profile.delete.releasedIn", { name: orgName }),
                  buckets.released,
                ),
              ]
            : []),
          ...(buckets.withdrawn.length > 0
            ? [
                plainSection(
                  `withdrawn:${organization.id}`,
                  t("web.account.profile.delete.withdrawnIn", {
                    name: orgName,
                  }),
                  buckets.withdrawn,
                ),
              ]
            : []),
          plainSection(
            `stays:${organization.id}`,
            t("web.account.profile.delete.staysIn", { name: orgName }),
            stayLines,
          ),
        ];
      },
    ),
  ];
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
