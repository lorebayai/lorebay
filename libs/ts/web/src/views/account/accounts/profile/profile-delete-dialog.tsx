import { useTranslations } from "#translator";
import { AgentMark } from "@lorebay/ui/agent-mark";
import {
  ConfirmDialog,
  type ConfirmDialogSection,
} from "@lorebay/ui/confirm-dialog";
import { Link } from "@lorebay/ui/link";
import type { Translate } from "@lorebay/ui/messages";
import { Notice } from "@lorebay/ui/notice";
import { useRef, type MouseEvent } from "react";
import type { ConfirmationPresence } from "../../../../shell/confirm-dialog-presence";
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

function deletionSections(
  t: Translate,
  deletion: DeleteAccount,
  includeWebhooks: boolean,
  exportHref: string | undefined,
  onFollow: (event: MouseEvent<HTMLAnchorElement>, href: string) => void,
  webBase: string,
  refusal?: string,
  refusalOrgs?: readonly DeletionRefusalOrg[],
): readonly ConfirmDialogSection[] {
  const personal = deletion.personal;
  return [
    ...(refusal
      ? [
          {
            id: "refusal",
            heading: "",
            content: (
              <Notice role="alert" tone="danger">
                {refusal}
              </Notice>
            ),
            ...(refusalOrgs && refusalOrgs.length > 0
              ? {
                  rows: refusalOrgs.map((org) => {
                    const membersHref =
                      basedRouteHref(webBase, "members", {
                        namespace: org.slug,
                      }) ?? routePath("members", { namespace: org.slug });
                    return [
                      <bdi key={org.id} dir="auto">
                        {org.name}
                      </bdi>,
                      <Link
                        href={membersHref}
                        aria-label={t(
                          "web.account.profile.delete.membersLabel",
                          {
                            name: isolate(org.name),
                          },
                        )}
                        onClick={(event) => {
                          onFollow(event, membersHref);
                        }}
                      >
                        {t("web.account.profile.delete.members")}
                      </Link>,
                      org.id,
                    ] as const;
                  }),
                }
              : {}),
          },
        ]
      : []),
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
    ...(deletion.lines && deletion.lines.length > 0
      ? [
          {
            id: "host-lines",
            heading: t("web.account.profile.delete.hostHeading"),
            contentStyle: "plain" as const,
            content: (
              <ul>
                {deletion.lines.map((line, index) => (
                  <li key={index}>{line}</li>
                ))}
              </ul>
            ),
          },
        ]
      : []),
  ];
}

export function ProfileDeleteDialog({
  deletion,
  includeWebhooks,
  exportHref,
  onFollow,
  webBase,
  compact,
  refusal,
  refusalOrgs,
  error,
  deleting,
  onClose,
  onDelete,
  finalFocus,
  presence,
}: {
  deletion: DeleteAccount;
  includeWebhooks: boolean;
  exportHref?: string;
  onFollow: (event: MouseEvent<HTMLAnchorElement>, href: string) => void;
  webBase: string;
  compact: boolean;
  refusal?: string;
  refusalOrgs?: readonly DeletionRefusalOrg[];
  error?: string;
  deleting?: boolean;
  onClose: () => void;
  onDelete: (action: DeleteAccount, typed: string) => void;
  finalFocus: () => HTMLElement | null;
  presence: ConfirmationPresence;
}) {
  const t = useTranslations();
  const typedRef = useRef("");
  const byUsername = deletion.by === "username";
  const readOnly = Boolean(refusal);
  return (
    <ConfirmDialog
      {...presence}
      dismissible={!deleting}
      presentation={compact ? "full" : "dialog"}
      variant="counted-effects"
      tone="danger"
      title={t("web.account.profile.delete.title")}
      description={t("web.account.profile.delete.description")}
      sections={deletionSections(
        t,
        deletion,
        includeWebhooks,
        exportHref,
        onFollow,
        webBase,
        refusal,
        refusalOrgs,
      )}
      confirmation={
        readOnly
          ? undefined
          : {
              confirmationText: deletion.confirmation,
              normalizeValue: (value) =>
                normalizeConfirmationValue(value, deletion.by),
              onValueChange: (value) => {
                typedRef.current = value;
              },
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
              inputMode: byUsername ? undefined : "email",
            }
      }
      confirmLabel={t(
        deleting
          ? "web.account.profile.delete.deleting"
          : deletion.freshSignInRequired
            ? "web.account.profile.delete.continueToSignIn"
            : "web.account.profile.delete.confirm",
      )}
      confirmDisabled={readOnly || deleting}
      cancelLabel={t(
        readOnly
          ? "web.account.profile.delete.close"
          : "web.account.profile.delete.cancel",
      )}
      finalFocus={finalFocus}
      onOpenChange={(open, details) => {
        if (!open && details.reason !== "action" && !deleting) onClose();
      }}
      onConfirm={() => {
        if (!readOnly && !deleting) onDelete(deletion, typedRef.current);
      }}
    >
      {error && (
        <Notice role="alert" tone="danger">
          {error}
        </Notice>
      )}
    </ConfirmDialog>
  );
}
