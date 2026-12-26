import { useTranslations } from "#translator";
import { AgentMark } from "@lorebay/ui/agent-mark";
import {
  ConfirmDialog,
  type ConfirmDialogSection,
} from "@lorebay/ui/confirm-dialog";
import { useFormats, type Formats } from "@lorebay/ui/format";
import { Link } from "@lorebay/ui/link";
import type { Translate } from "@lorebay/ui/messages";
import { Notice } from "@lorebay/ui/notice";
import type { MouseEvent } from "react";
import type { ConfirmationPresence } from "../../../../shell/confirm-dialog-presence";
import type { DeleteAccount } from "./model";

const isolate = (value: string) => `\u2068${value}\u2069`;

function deletionSections(
  t: Translate,
  format: Formats,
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
            [
              t("web.account.profile.delete.orgTokens", {
                count: organization.tokens,
              }),
              t("web.account.profile.delete.end"),
              "tokens",
            ],
            ...organization.agents.flatMap((agent) => {
              const working =
                agent.working.length > 0
                  ? format.list(
                      agent.working.map((name, index) => (
                        <bdi key={index}>{name}</bdi>
                      )),
                      "comma",
                    )
                  : undefined;
              const effects =
                working !== undefined && agent.requests > 0
                  ? t.rich("web.account.profile.delete.workingAndRequests", {
                      working: () => working,
                      count: agent.requests,
                    })
                  : working !== undefined
                    ? t.rich("web.account.profile.delete.workingCanceled", {
                        working: () => working,
                      })
                    : agent.requests > 0
                      ? t("web.account.profile.delete.requestsWithdrawn", {
                          count: agent.requests,
                        })
                      : t("web.account.profile.delete.noOpenWork");
              return [
                [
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
                ] as const,
                ...agent.goals.map(
                  ({ id, label }) =>
                    [
                      label,
                      t("web.account.profile.delete.losesAgent"),
                      `goal:${agent.id}:${id}`,
                    ] as const,
                ),
                ...agent.planned.map(
                  ({ id, label }) =>
                    [
                      <span>
                        {t.rich("web.account.profile.delete.plannedTask", {
                          label: () => <bdi>{label}</bdi>,
                        })}
                      </span>,
                      t("web.account.profile.delete.returnsToPlanned"),
                      `planned:${agent.id}:${id}`,
                    ] as const,
                ),
              ];
            }),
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
          ],
        },
      ],
    ),
  ];
}

export function ProfileDeleteDialog({
  deletion,
  includeWebhooks,
  exportHref,
  onFollow,
  compact,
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
  compact: boolean;
  error?: string;
  deleting?: boolean;
  onClose: () => void;
  onDelete: (action: DeleteAccount) => void;
  finalFocus: () => HTMLElement | null;
  presence: ConfirmationPresence;
}) {
  const t = useTranslations();
  const format = useFormats();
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
        format,
        deletion,
        includeWebhooks,
        exportHref,
        onFollow,
      )}
      confirmation={{
        confirmationText: deletion.email,
        confirmationLabel: t("web.account.profile.delete.confirmLabel"),
        required: true,
        confirmationDescription: deletion.email,
        mismatchMessage: t("web.account.profile.delete.mismatch"),
        blockedLabel: t("web.account.profile.delete.blocked"),
        inputMode: "email",
      }}
      confirmLabel={t(
        deleting
          ? "web.account.profile.delete.deleting"
          : deletion.freshSignInRequired
            ? "web.account.profile.delete.continueToSignIn"
            : "web.account.profile.delete.confirm",
      )}
      confirmDisabled={deleting}
      cancelLabel={t("web.account.profile.delete.cancel")}
      finalFocus={finalFocus}
      onOpenChange={(open, details) => {
        if (!open && details.reason !== "action" && !deleting) onClose();
      }}
      onConfirm={() => {
        if (!deleting) onDelete(deletion);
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
