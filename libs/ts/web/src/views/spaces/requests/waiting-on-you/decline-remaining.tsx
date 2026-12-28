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
import { useState } from "react";
import { useKeptDraft } from "../../../../shell/kept-draft";
import type { Settled } from "../request";
import { emptyReason, ReasonForm } from "./decision-reason";
import css from "./decision-view.module.css";
import type { KnowledgeReviewActions } from "./review-evidence";

export function DeclineRemaining({
  keptAs,
  proposals,
  knowledge,
  settled,
  phone,
}: {
  keptAs: string;
  proposals: readonly { id: string; state: string; change: { hash: string } }[];
  knowledge?: KnowledgeReviewActions;
  settled: Settled;
  phone: boolean;
}) {
  const t = useTranslations();
  const [chosen, setChosen] = useState<string[]>([]);
  const [draft, setDraft] = useKeptDraft(keptAs, "remaining", emptyReason);
  const [sending, setSending] = useState(false);
  const choices = proposals.flatMap(({ id, state, change }) => {
    if (
      state !== "open" ||
      settled[id] ||
      knowledge?.canBatchDecline?.(id) === false
    )
      return [];
    const send = knowledge?.decline(id);
    return send ? [{ key: `${id}:${change.hash}`, send }] : [];
  });
  const sameChoices =
    chosen.length === choices.length &&
    chosen.every((key, index) => key === choices[index]?.key);

  async function decline(reason: string) {
    if (!sameChoices || sending) return;
    setSending(true);
    try {
      for (const { send } of choices) {
        const result = send(reason, { reasonText: reason });
        if (result && !(await result)) return;
      }
      setDraft(emptyReason);
    } finally {
      setSending(false);
      setChosen([]);
    }
  }

  if (proposals.length < 2 || (!choices.length && !sending)) return null;
  const title = t("web.requests.knowledgeReview.declineRemaining", {
    count: chosen.length,
  });
  return (
    <Dialog
      presentation={phone ? "sheet" : "dialog"}
      open={chosen.length > 0 && (sameChoices || sending)}
      onOpenChange={(open, details) => {
        if (sending) details.cancel();
        else setChosen(open ? choices.map(({ key }) => key) : []);
      }}
    >
      <DialogTrigger
        render={<Button variant="secondary" disabled={!choices.length} />}
      >
        {t("web.requests.decisionView.declineEllipsis")}
      </DialogTrigger>
      <DialogBackdrop />
      <DialogContent layout="form">
        <DialogHeader>
          <DialogTitle>{title}</DialogTitle>
        </DialogHeader>
        <DialogBody>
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
  );
}
