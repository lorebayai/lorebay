import { AgentMark } from "@lorebay/ui/agent-mark";
import {
  type ConfirmDialogSection,
  type ConfirmDialogSummaryRow,
} from "@lorebay/ui/confirm-dialog";
import { Link } from "@lorebay/ui/link";
import type { Translate } from "@lorebay/ui/messages";
import { Notice } from "@lorebay/ui/notice";
import type { MouseEvent } from "react";
import { basedRouteHref } from "../../../../shell/route-navigation";
import { routePath } from "../../../../routes";
import {
  normalizeConfirmationValue,
  type DeleteAccount,
  type DeletionRefusalOrg,
} from "./model";

const isolate = (value: string) => `\u2068${value}\u2069`;

function countLines(
  t: Translate,
  counts: {
    tasksCanceled: number;
    plannedTasksReturned: number;
    goalsReleased: number;
    requests: number;
  },
): string[] {
  const lines: string[] = [];
  if (counts.tasksCanceled > 0) {
    lines.push(
      t("web.account.profile.delete.tasksCanceled", {
        count: counts.tasksCanceled,
      }),
    );
  }
  if (counts.plannedTasksReturned > 0) {
    lines.push(
      t("web.account.profile.delete.plannedTasksReturned", {
        count: counts.plannedTasksReturned,
      }),
    );
  }
  if (counts.goalsReleased > 0) {
    lines.push(
      t("web.account.profile.delete.goalsReleased", {
        count: counts.goalsReleased,
      }),
    );
  }
  if (counts.requests > 0) {
    lines.push(
      t("web.account.profile.delete.requestsWithdrawn", {
        count: counts.requests,
      }),
    );
  }
  return lines;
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

function gainingPrivateSpaces(deletion: DeleteAccount) {
  return deletion.organizations.flatMap((org) =>
    (org.spaceOwners ?? []).filter(
      (space) => space.private && space.gainingOwnerIds.length > 0,
    ),
  );
}

export function deletionPhoneSummary(
  t: Translate,
  deletion: DeleteAccount,
): string {
  const gaining = gainingPrivateSpaces(deletion);
  const onlyGaining = gaining.length === 1 ? gaining[0] : undefined;
  if (onlyGaining) {
    if (onlyGaining.gainingOwnerIds.length === 1) {
      const owner = onlyGaining.owners.find(
        (person) => person.id === onlyGaining.gainingOwnerIds[0],
      );
      if (owner) {
        return t("web.account.profile.delete.phoneSummaryPrivate", {
          name: isolate(owner.name),
          space: isolate(onlyGaining.spaceName),
        });
      }
    }
  }
  if (gaining.length > 0) {
    return t("web.account.profile.delete.phoneSummaryPrivateMany", {
      count: gaining.length,
    });
  }
  return t("web.account.profile.delete.phoneSummary");
}

export function deletionSummaryRows(
  t: Translate,
  deletion: DeleteAccount,
): ConfirmDialogSummaryRow[] {
  const rows: ConfirmDialogSummaryRow[] = [];
  const personal = deletion.personal;
  if (personal && hasPersonalData(personal)) {
    rows.push({
      id: "personal",
      label: t("web.account.profile.delete.personalData"),
      value: t("web.account.profile.delete.personalSpacesGoals", {
        spaces: personal.spaces,
        goals: personal.goals,
      }),
    });
  }
  const gaining = gainingPrivateSpaces(deletion);
  const firstGaining = gaining[0];
  if (
    gaining.length === 1 &&
    firstGaining &&
    firstGaining.gainingOwnerIds.length === 1
  ) {
    const owner = firstGaining.owners.find(
      (person) => person.id === firstGaining.gainingOwnerIds[0],
    );
    if (owner) {
      rows.push({
        id: "private-owners",
        label: t("web.account.profile.delete.privateSpaceLabel", {
          space: isolate(firstGaining.spaceName),
        }),
        value: t("web.account.profile.delete.ownerCanRead", {
          name: isolate(owner.name),
        }),
      });
    }
  } else if (gaining.length > 0) {
    rows.push({
      id: "private-owners",
      label: t("web.account.profile.delete.privateSpacesCount", {
        count: gaining.length,
      }),
      value: t("web.account.profile.delete.ownersCanRead"),
    });
  }
  const passingGoals = deletion.organizations.flatMap(
    (org) => org.passingGoals ?? [],
  );
  if (passingGoals.length === 1 && passingGoals[0]) {
    rows.push({
      id: "passing-goals",
      label: t("web.account.profile.delete.passingGoalRow", {
        title: isolate(passingGoals[0].title),
      }),
      value: t("web.account.profile.delete.passingTo", {
        name: isolate(passingGoals[0].recipient.name),
      }),
    });
  } else if (passingGoals.length > 1) {
    const recipients = new Set(passingGoals.map((goal) => goal.recipient.id));
    const firstRecipient = passingGoals[0]?.recipient.name;
    rows.push({
      id: "passing-goals",
      label: t("web.account.profile.delete.passingGoalsCount", {
        count: passingGoals.length,
      }),
      value:
        recipients.size === 1 && firstRecipient
          ? t("web.account.profile.delete.passingTo", {
              name: isolate(firstRecipient),
            })
          : t("web.account.profile.delete.multipleRecipients"),
    });
  }
  const canceled = deletion.organizations.reduce(
    (sum, org) =>
      sum +
      org.agents.reduce((inner, agent) => inner + agent.tasksCanceled, 0) +
      (org.privateWork?.tasksCanceled ?? 0),
    0,
  );
  if (rows.length < 3 && canceled > 0) {
    rows.push({
      id: "canceled-tasks",
      label: t("web.account.profile.delete.tasksCanceledRow", {
        count: canceled,
      }),
      value: t("web.account.profile.delete.agentsDisconnect"),
    });
  }
  const passingRequests = deletion.organizations.reduce(
    (sum, org) =>
      sum +
      (org.passingRequests ?? []).reduce(
        (inner, group) => inner + group.count,
        0,
      ),
    0,
  );
  if (rows.length < 3 && passingRequests > 0) {
    rows.push({
      id: "passing-requests",
      label: t("web.account.profile.delete.passingRequestsRow", {
        count: passingRequests,
      }),
      value: t("web.account.profile.delete.multipleRecipients"),
    });
  }
  return rows;
}

export function deletionSections(
  t: Translate,
  deletion: DeleteAccount,
  includeWebhooks: boolean,
  exportHref: string | undefined,
  onFollow: (event: MouseEvent<HTMLAnchorElement>, href: string) => void,
): readonly ConfirmDialogSection[] {
  const personal = deletion.personal;
  return [
    {
      id: "personal",
      heading: t("web.account.profile.delete.goesHeading"),
      rows: [
        ...(personal
          ? [
              [
                t("web.account.profile.delete.personalSpaces", {
                  count: personal.spaces,
                }),
                exportHref ? (
                  <Link
                    href={exportHref}
                    onClick={(event) => {
                      onFollow(event, exportHref);
                    }}
                  >
                    {t("web.account.profile.delete.exportSpaces")}
                  </Link>
                ) : (
                  t("web.account.profile.delete.deleted")
                ),
                "spaces",
              ] as const,
              [
                t("web.account.profile.delete.goalsAndFiles", {
                  goals: personal.goals,
                  files: personal.files,
                }),
                t("web.account.profile.delete.deleted"),
                "work",
              ] as const,
              [
                includeWebhooks && personal.webhooks !== undefined
                  ? t("web.account.profile.delete.personalAccessWebhooks", {
                      agents: personal.agents,
                      tokens: personal.tokens,
                      webhooks: personal.webhooks,
                    })
                  : t("web.account.profile.delete.personalAccess", {
                      agents: personal.agents,
                      tokens: personal.tokens,
                    }),
                t("web.account.profile.delete.deleted"),
                "access",
              ] as const,
            ]
          : []),
        [
          t("web.account.profile.delete.inboxAndSettings"),
          t("web.account.profile.delete.deleted"),
          "inbox",
        ],
      ],
    },
    ...deletion.organizations.flatMap(
      (organization): ConfirmDialogSection[] => [
        {
          id: `stops:${organization.id}`,
          heading: t("web.account.profile.delete.stopsIn", {
            name: isolate(organization.name),
          }),
          rows: [
            [
              t("web.account.profile.delete.orgAgents", {
                count: organization.agents.length,
              }),
              t("web.account.profile.delete.disconnect"),
              "agents",
            ],
            [
              t("web.account.profile.delete.orgSignIns", {
                count: organization.signIns,
              }),
              t("web.account.profile.delete.end"),
              "sign-ins",
            ],
            ...(organization.cliSignIns && organization.cliSignIns > 0
              ? [
                  [
                    t("web.account.profile.delete.orgCliSignIns", {
                      count: organization.cliSignIns,
                    }),
                    t("web.account.profile.delete.end"),
                    "cli-sign-ins",
                  ] as const,
                ]
              : []),
            [
              t("web.account.profile.delete.orgTokens", {
                count: organization.tokens,
              }),
              t("web.account.profile.delete.end"),
              "tokens",
            ],
            ...organization.agents.map((agent) => {
              const lines = countLines(t, agent);
              const effects =
                lines.length > 0
                  ? lines.map((line, index) => <div key={index}>{line}</div>)
                  : t("web.account.profile.delete.noOpenWork");
              return [
                <AgentMark
                  variant="plain"
                  key={agent.id}
                  name={agent.name}
                  harness={agent.harness}
                  tone={agent.tone}
                  nested
                />,
                effects,
                `agent:${agent.id}`,
              ] as const;
            }),
            ...(organization.privateWork && organization.privateWork.spaces > 0
              ? [
                  [
                    t("web.account.profile.delete.inPrivateSpaces", {
                      count: organization.privateWork.spaces,
                    }),
                    countLines(t, {
                      tasksCanceled: organization.privateWork.tasksCanceled,
                      plannedTasksReturned:
                        organization.privateWork.plannedTasksReturned,
                      goalsReleased: organization.privateWork.goalsReleased,
                      requests: organization.privateWork.requestsWithdrawn,
                    }).map((line, index) => <div key={index}>{line}</div>),
                    `private-work:${organization.id}`,
                  ] as const,
                ]
              : []),
            ...(organization.withdrawnRequests ?? []).map(
              (group, index) =>
                [
                  group.spaceName
                    ? t("web.account.profile.delete.withdrawnRequests", {
                        count: group.count,
                        space: isolate(group.spaceName),
                      })
                    : t("web.account.profile.delete.withdrawnRequestsOutside", {
                        count: group.count,
                      }),
                  t("web.account.profile.delete.end"),
                  `withdrawn:${organization.id}:${group.spaceId ?? String(index)}`,
                ] as const,
            ),
          ],
        },
        {
          id: `stays:${organization.id}`,
          heading: t("web.account.profile.delete.staysIn", {
            name: isolate(organization.name),
          }),
          rows: [
            [
              t("web.account.profile.delete.yourWork"),
              t("web.account.profile.delete.formerMember"),
            ],
            ...(organization.spaceOwners ?? []).map((space) => {
              const gaining = new Set(space.gainingOwnerIds);
              const ownerLabels = space.owners.map((owner) =>
                gaining.has(owner.id)
                  ? t("web.account.profile.delete.gainsReadAccess", {
                      name: isolate(owner.name),
                    })
                  : isolate(owner.name),
              );
              const label = space.private
                ? t("web.account.profile.delete.privateSpaceLabel", {
                    space: isolate(space.spaceName),
                  })
                : isolate(space.spaceName);
              const onlyOwner = ownerLabels[0];
              return [
                label,
                ownerLabels.length === 1 && onlyOwner
                  ? t("web.account.profile.delete.newOwner", {
                      name: onlyOwner,
                    })
                  : t("web.account.profile.delete.newOwners", {
                      names: ownerLabels.join(", "),
                    }),
                `owners:${organization.id}:${space.spaceId}`,
              ] as const;
            }),
            ...(organization.passingGoals ?? []).map(
              (goal) =>
                [
                  t("web.account.profile.delete.passingGoalInSpace", {
                    key: isolate(goal.key),
                    title: isolate(goal.title),
                    space: isolate(goal.spaceName),
                  }),
                  t("web.account.profile.delete.passingTo", {
                    name: isolate(goal.recipient.name),
                  }),
                  `goal:${organization.id}:${goal.spaceId}:${goal.goalId}`,
                ] as const,
            ),
            ...(organization.passingRequests ?? []).map(
              (group, index) =>
                [
                  t("web.account.profile.delete.passingRequests", {
                    count: group.count,
                    space: isolate(group.spaceName ?? ""),
                  }),
                  group.recipient
                    ? t("web.account.profile.delete.passingTo", {
                        name: isolate(group.recipient.name),
                      })
                    : t("web.account.profile.delete.passingNoRecipient"),
                  `passing:${organization.id}:${group.spaceId ?? String(index)}`,
                ] as const,
            ),
          ],
        },
      ],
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
