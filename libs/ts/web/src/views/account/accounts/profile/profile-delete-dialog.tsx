import { useTranslations } from "#translator";
import { ChangeSummary } from "@lorebay/ui/change-summary";
import { useFormats } from "@lorebay/ui/format";
import { ConfirmDialog } from "@lorebay/ui/confirm-dialog";
import { useMedia } from "@lorebay/ui/goal-live-road";
import { Notice } from "@lorebay/ui/notice";
import { useRef, type MouseEvent } from "react";
import { changeSummaryFacts } from "../../../../shell/change-summary-facts";
import type { ConfirmationPresence } from "../../../../shell/confirm-dialog-presence";
import type { DeleteAccount, DeletionRefusalOrg } from "./model";
import {
  deletionChangeSummary,
  deletionRequiredContent,
  deletionConfirmation,
} from "./deletion-content";

const PHONE_SHEET_MEDIA = "(width < 600px)";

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
  const format = useFormats();
  const { summary, newlyReadable, agents, totalCounts, phoneCounts } =
    deletionChangeSummary(t, format, deletion, {
      includeWebhooks,
      exportHref,
      onFollow,
    });
  const passes = format.list(
    (
      [
        [
          "spaces",
          deletion.organizations.reduce(
            (sum, org) => sum + (org.spaceOwners?.length ?? 0),
            0,
          ),
        ],
        [
          "goals",
          deletion.organizations.reduce(
            (sum, org) => sum + (org.passingGoals?.length ?? 0),
            0,
          ),
        ],
        [
          "requests",
          deletion.organizations.reduce(
            (sum, org) =>
              sum +
              (org.passingRequests ?? []).reduce(
                (count, row) => count + (row.recipient ? row.count : 0),
                0,
              ),
            0,
          ),
        ],
      ] as const
    ).flatMap(([kind, count]) =>
      count > 0 ? [t("web.changeSummary.passes", { kind, count })] : [],
    ),
    "comma",
  );
  const work = format.list(
    [
      ...(agents.length
        ? [t("web.changeSummary.agents", { count: agents.length })]
        : []),
      ...totalCounts,
    ],
    "comma",
  );
  const privateWarning = newlyReadable && {
    label: newlyReadable.space.label,
    value: t("web.changeSummary.canRead", { name: newlyReadable.person.name }),
  };
  const phoneWarning =
    newlyReadable &&
    t("web.changeSummary.canReadSpace", {
      name: `\u2068${newlyReadable.person.name}\u2069`,
      space: `\u2068${newlyReadable.space.label}\u2069`,
    });
  const belowPhoneSheet = useMedia(PHONE_SHEET_MEDIA);
  const useSheet = belowPhoneSheet && compact;
  const timing = t("web.account.profile.delete.timingSentence");
  const phoneWork = format.list(
    [
      ...(agents.length
        ? [t("web.changeSummary.agentsStop", { count: agents.length })]
        : []),
      ...phoneCounts,
    ],
    "and",
  );
  const phoneEffects = [
    phoneWarning,
    phoneWork && t("web.changeSummary.effects", { work: phoneWork }),
  ]
    .filter(Boolean)
    .join(" ");
  const typedRef = useRef("");
  const readOnly = Boolean(refusal);
  const variantProps = readOnly
    ? { variant: "with-consequences" as const }
    : {
        variant: "type-to-confirm" as const,
        ...deletionConfirmation(t, deletion),
        onValueChange: (value: string) => {
          typedRef.current = value;
        },
      };
  return (
    <ConfirmDialog
      {...presence}
      {...variantProps}
      dismissible={!deleting}
      presentation={useSheet ? "sheet" : "dialog"}
      tone="danger"
      title={t("web.account.profile.delete.title")}
      description={
        useSheet && !readOnly && phoneEffects
          ? t("web.changeSummary.phoneSummary", {
              timing,
              effects: phoneEffects,
            })
          : timing
      }
      facts={
        useSheet || readOnly
          ? undefined
          : changeSummaryFacts(
              privateWarning,
              { label: passes, value: t("web.changeSummary.passOn") },
              { label: work, value: t("web.changeSummary.stop") },
            )
      }
      consequences={deletionRequiredContent(
        t,
        deletion,
        onFollow,
        webBase,
        refusal,
        refusalOrgs,
      )}
      changes={readOnly ? undefined : <ChangeSummary {...summary} />}
      notice={
        error && (
          <Notice role="alert" tone="danger">
            {error}
          </Notice>
        )
      }
      confirmLoading={readOnly ? undefined : deleting}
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
    />
  );
}
