import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import {
  Dialog,
  DialogBackdrop,
  DialogBody,
  DialogContent,
  DialogHeader,
  DialogTitle,
  DialogTrigger,
} from "@lorebay/ui/dialog";
import { Notice } from "@lorebay/ui/notice";
import { useState } from "react";
import type { KnowledgeReview } from "../../../../api/decision-review";
import { useKeptDraft } from "../../../../shell/kept-draft";
import type { Settled } from "../request";
import type { useHeldRequest } from "../use-held";
import { ActionRow } from "./action-row";
import { emptyReason, ReasonForm } from "./decision-reason";
import css from "./decision-view.module.css";
import { RevisedNotice, type KnowledgeReviewActions } from "./review-evidence";

export function DeclineRemaining({
  keptAs,
  proposals,
  knowledge,
  settled,
  revised,
  phone,
}: {
  keptAs: string;
  proposals: readonly {
    id: string;
    state: string;
    revised_at?: string;
    change: { hash: string };
    proposed_by: KnowledgeReview["proposed_by"];
  }[];
  knowledge?: KnowledgeReviewActions;
  settled: Settled;
  revised?: ReturnType<typeof useHeldRequest>["revised"];
  phone: boolean;
}) {
  const t = useTranslations();
  const [chosen, setChosen] = useState<string[]>([]);
  const [draft, setDraft] = useKeptDraft(keptAs, "remaining", emptyReason);
  const [sending, setSending] = useState(false);
  const [recorded, setRecorded] = useState(0);
  const choices = proposals.flatMap((proposal) => {
    const { id, state, change } = proposal;
    if (
      state !== "open" ||
      settled[id] ||
      knowledge?.canBatchDecline?.(id) === false
    )
      return [];
    const send = knowledge?.decline(id);
    return send ? [{ key: `${id}:${change.hash}`, send, proposal }] : [];
  });
  const revisedEntry = choices
    .map(({ proposal }) => ({ proposal, revision: revised?.(proposal) }))
    .find(
      (
        entry,
      ): entry is {
        proposal: (typeof choices)[number]["proposal"];
        revision: NonNullable<
          ReturnType<ReturnType<typeof useHeldRequest>["revised"]>
        >;
      } => entry.revision !== undefined,
    );
  const hasRevised = revisedEntry !== undefined;
  const sameChoices =
    chosen.length === choices.length &&
    chosen.every((key, index) => key === choices[index]?.key);

  async function decline(reason: string) {
    if (!sameChoices || sending || hasRevised) return;
    setSending(true);
    let done = 0;
    try {
      for (const { send } of choices) {
        const result = send(reason, { reasonText: reason });
        if (result && !(await result)) {
          setRecorded(done);
          return;
        }
        done += 1;
      }
      setDraft(emptyReason);
    } finally {
      setSending(false);
      setChosen([]);
    }
  }

  // A later refusal must not read as if nothing was declined.
  const declined = recorded > 0 &&
    proposals.some(({ id, state }) => state === "open" && !settled[id]) && (
      <Notice role="status" className={css.declinedCount}>
        {t("web.requests.knowledgeReview.declinedBeforeRefusal", {
          count: recorded,
        })}
      </Notice>
    );
  if (proposals.length < 2) return null;
  if (!choices.length && !sending) return declined;
  const title = t("web.requests.knowledgeReview.declineRemaining", {
    count: chosen.length,
  });
  return (
    <>
      {declined}
      <Dialog
        presentation={phone ? "sheet" : "dialog"}
        open={chosen.length > 0 && (sameChoices || sending)}
        onOpenChange={(open, details) => {
          if (sending) details.cancel();
          else {
            if (open) setRecorded(0);
            setChosen(open && !hasRevised ? choices.map(({ key }) => key) : []);
          }
        }}
      >
        <ActionRow>
          <DialogTrigger
            render={
              <Button
                variant="secondary"
                data-decline-remaining=""
                disabled={!choices.length || hasRevised}
                focusableWhenDisabled
              />
            }
          >
            {t("web.requests.decisionView.declineEllipsis")}
          </DialogTrigger>
        </ActionRow>
        <DialogBackdrop />
        <DialogContent layout="form">
          <DialogHeader>
            <DialogTitle>{title}</DialogTitle>
          </DialogHeader>
          <DialogBody>
            {revisedEntry && (
              <RevisedNotice
                proposer={revisedEntry.proposal.proposed_by}
                revised={revisedEntry.revision}
                onShow={() => {
                  setChosen([]);
                  revisedEntry.revision.show();
                }}
              />
            )}
            <ReasonForm
              form={{
                label: t("web.requests.reasonForm.reason"),
                variant: "optional",
                options: [],
                submit: title,
              }}
              phone={phone}
              stacked
              confirmation={{ tone: "danger", blockedLabel: title }}
              actionClassName={css.fullWidthDecision}
              disabled={sending || !sameChoices}
              readOnly={hasRevised}
              draft={{ value: draft, onValueChange: setDraft, focus: true }}
              send={(reason) => {
                void decline(reason);
              }}
              cancel={() => {
                if (!sending) setChosen([]);
              }}
            />
          </DialogBody>
        </DialogContent>
      </Dialog>
    </>
  );
}
