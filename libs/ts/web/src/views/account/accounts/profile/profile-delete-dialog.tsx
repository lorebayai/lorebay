import { AgentMark } from "@lorebay/ui/agent-mark";
import {
  ConfirmDialog,
  type ConfirmDialogSection,
} from "@lorebay/ui/confirm-dialog";
import type { ConfirmationPresence } from "../../../../shell/confirm-dialog-presence";
import { Link } from "@lorebay/ui/link";
import { Notice } from "@lorebay/ui/notice";
import type { MouseEvent } from "react";
import type { DeleteAccount } from "./model";

function count(value: number, label: string) {
  return `${String(value)} ${label}${value === 1 ? "" : "s"}`;
}

function deletionSections(
  deletion: DeleteAccount,
  includeWebhooks: boolean,
  exportHref: string | undefined,
  onFollow: (event: MouseEvent<HTMLAnchorElement>, href: string) => void,
): readonly ConfirmDialogSection[] {
  const personal = deletion.personal;
  return [
    {
      id: "personal",
      heading: "Goes from your account",
      rows: [
        ...(personal
          ? [
              [
                count(personal.spaces, "personal space"),
                exportHref ? (
                  <Link
                    href={exportHref}
                    onClick={(event) => {
                      onFollow(event, exportHref);
                    }}
                  >
                    Export my spaces ›
                  </Link>
                ) : (
                  "Deleted"
                ),
                "spaces",
              ] as const,
              [
                `${count(personal.goals, "goal")} · ${count(personal.files, "file")}`,
                "Deleted",
                "work",
              ] as const,
              [
                [
                  count(personal.agents, "personal agent"),
                  count(personal.tokens, "token"),
                  includeWebhooks && personal.webhooks !== undefined
                    ? count(personal.webhooks, "webhook")
                    : undefined,
                ]
                  .filter(Boolean)
                  .join(" · "),
                "Deleted",
                "access",
              ] as const,
            ]
          : []),
        ["Your Inbox and settings", "Deleted", "inbox"],
      ],
    },
    ...deletion.organizations.flatMap(
      (organization): ConfirmDialogSection[] => [
        {
          id: `stops:${organization.id}`,
          heading: `Stops in ${organization.name}`,
          rows: [
            [
              count(organization.agents.length, "agent"),
              "Disconnect",
              "agents",
            ],
            [count(organization.signIns, "tool sign-in"), "End", "sign-ins"],
            [count(organization.tokens, "token"), "End", "tokens"],
            ...organization.agents.flatMap((agent) => {
              const effects = [
                agent.working.length > 0 &&
                  `${agent.working.join(", ")} canceled`,
                agent.requests > 0 &&
                  `${count(agent.requests, "request")} withdrawn`,
              ]
                .filter(Boolean)
                .join(" · ");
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
                  effects || "No open work",
                  `agent:${agent.id}`,
                ] as const,
                ...agent.goals.map(
                  ({ id, label }) =>
                    [
                      label,
                      "Loses its agent",
                      `goal:${agent.id}:${id}`,
                    ] as const,
                ),
                ...agent.planned.map(
                  ({ id, label }) =>
                    [
                      `Planned task · ${label}`,
                      "Returns to Planned",
                      `planned:${agent.id}:${id}`,
                    ] as const,
                ),
              ];
            }),
          ],
        },
        {
          id: `stays:${organization.id}`,
          heading: `Stays in ${organization.name}`,
          rows: [["Your work", "Shown as a former member’s"]],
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
  return (
    <ConfirmDialog
      {...presence}
      dismissible={!deleting}
      presentation={compact ? "sheet" : "dialog"}
      variant="counted-effects"
      tone="danger"
      title="Delete your account for good?"
      description="This happens now and cannot be undone."
      sections={deletionSections(
        deletion,
        includeWebhooks,
        exportHref,
        onFollow,
      )}
      confirmation={{
        confirmationText: deletion.email,
        confirmationLabel: "Type your email to confirm",
        required: true,
        confirmationDescription: deletion.email,
        mismatchMessage: "That doesn’t match your email.",
        blockedLabel: "Enter your email to delete",
        inputMode: "email",
      }}
      confirmLabel={
        deleting
          ? "Deleting your account…"
          : deletion.freshSignInRequired
            ? "Continue to sign in"
            : "Delete my account"
      }
      confirmDisabled={deleting}
      cancelLabel="Keep my account"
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
