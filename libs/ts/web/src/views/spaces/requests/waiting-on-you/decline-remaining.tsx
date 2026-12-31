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
import { useFormats } from "@lorebay/ui/format";
import { useRef, useState } from "react";
import type { DecisionReview } from "../../../../api/decision-review";
import { useKeptDraft } from "../../../../shell/kept-draft";
import { scrollContainer } from "../../../../shell/list-motion";
import type { Settled } from "../request";
import type { useHeldRequest } from "../use-held";
import { ActionRow } from "./action-row";
import { emptyReason, ReasonForm } from "./decision-reason";
import css from "./decision-view.module.css";
import { RevisedNotice, type KnowledgeReviewActions } from "./review-evidence";

type Proposal = Extract<
  DecisionReview,
  { kind: "knowledge" }
>["proposals"][number];
type BatchAttempt = {
  asked: readonly { id: string; hash: string }[];
  stoppedAt: number;
};

export function DeclineRemaining({
  keptAs,
  proposals,
  latest,
  knowledge,
  settled,
  revised,
  phone,
}: {
  keptAs: string;
  proposals: readonly Proposal[];
  latest: readonly Proposal[];
  knowledge?: KnowledgeReviewActions;
  settled: Settled;
  revised?: ReturnType<typeof useHeldRequest>["revised"];
  phone: boolean;
}) {
  const t = useTranslations();
  const format = useFormats();
  const trigger = useRef<HTMLButtonElement>(null);
  const reveal = useRef<string | undefined>(undefined);
  const [chosen, setChosen] = useState<string[]>([]);
  const [draft, setDraft] = useKeptDraft(keptAs, "remaining", emptyReason);
  const [sending, setSending] = useState(false);
  const [attempt, setAttempt] = useState<BatchAttempt>();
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
  const revisions = proposals.flatMap((proposal) => {
    const revision = revised?.(proposal);
    return revision ? [{ proposal, revision }] : [];
  });
  const [firstRevision] = revisions;
  const hasRevised = firstRevision !== undefined;
  const sameChoices =
    chosen.length === choices.length &&
    chosen.every((key, index) => key === choices[index]?.key);

  async function decline(reason: string) {
    if (!sameChoices || sending || hasRevised) return;
    setSending(true);
    setAttempt(undefined);
    let stoppedAt = 0;
    try {
      for (const { send } of choices) {
        const result = send(reason, { reasonText: reason });
        if (result && !(await result)) return;
        stoppedAt += 1;
      }
      setDraft(emptyReason);
    } catch {
      return;
    } finally {
      if (stoppedAt < choices.length)
        setAttempt({
          asked: choices.map(({ proposal: { id, change } }) => ({
            id,
            hash: change.hash,
          })),
          stoppedAt,
        });
      setSending(false);
      setChosen([]);
    }
  }

  const titles = (items: readonly string[]) =>
    format.list(
      items.map((title) => `\u2068${title}\u2069`),
      "and",
    );
  const waiting: string[] = [];
  const revisedWaiting: string[] = [];
  const approved: string[] = [];
  let declined = 0;
  attempt?.asked.forEach((asked, index) => {
    const current = latest.find(({ id }) => id === asked.id);
    if (!current || current.takenBackBy) return;
    const { state, title, change } = current;
    const sameRevision = asked.hash === change.hash;
    if (
      state === "declined" ||
      (state === "open" && sameRevision && index < attempt.stoppedAt)
    ) {
      declined += 1;
    } else if (state === "approved") {
      approved.push(title);
    } else if (state === "open") {
      (sameRevision ? waiting : revisedWaiting).push(title);
    }
  });
  const otherOutcomes =
    waiting.length + revisedWaiting.length + approved.length;
  const stopped = !sending && otherOutcomes > 0 && (
    <Notice role="status" tone="warning" className={css.declinedCount}>
      {[
        declined > 0 &&
          t("web.requests.knowledgeReview.declinedBeforeRefusal", {
            count: declined,
          }),
        approved.length > 0 &&
          t("web.requests.knowledgeReview.alreadyApproved", {
            titles: titles(approved),
          }),
        revisedWaiting.length > 0 &&
          t("web.requests.knowledgeReview.declineRevisedWaiting", {
            titles: titles(revisedWaiting),
          }),
        waiting.length > 0 &&
          t("web.requests.knowledgeReview.declineWaiting", {
            titles: titles(waiting),
          }),
      ]
        .filter(Boolean)
        .join(" ")}
    </Notice>
  );
  if (proposals.length < 2) return stopped;
  if (!choices.length && !sending) return stopped;
  const title = t("web.requests.knowledgeReview.declineRemaining", {
    count: chosen.length,
  });
  return (
    <div>
      {stopped}
      <Dialog
        presentation={phone ? "sheet" : "dialog"}
        open={chosen.length > 0 && (sameChoices || sending)}
        onOpenChange={(open, details) => {
          if (sending) details.cancel();
          else {
            setChosen(open && !hasRevised ? choices.map(({ key }) => key) : []);
          }
        }}
      >
        <ActionRow>
          <DialogTrigger
            render={
              <Button
                ref={trigger}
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
        <DialogContent
          layout="form"
          finalFocus={() => {
            const id = reveal.current;
            reveal.current = undefined;
            if (!id) return trigger.current;
            const pane = trigger.current?.closest("[data-request-pane]");
            const change = pane?.querySelector<HTMLElement>(
              `[data-change="${CSS.escape(id)}"]`,
            );
            const target =
              change?.querySelector<HTMLElement>("[data-change-trigger]") ??
              change;
            if (!target) return trigger.current;
            const list = scrollContainer(target);
            if (list && pane?.contains(list)) {
              const inset = Number.parseFloat(
                getComputedStyle(list).paddingTop,
              );
              list.scrollTop +=
                target.getBoundingClientRect().top -
                list.getBoundingClientRect().top -
                list.clientTop -
                inset;
            }
            target.focus({ preventScroll: true });
            return target;
          }}
        >
          <DialogHeader>
            <DialogTitle>{title}</DialogTitle>
          </DialogHeader>
          <DialogBody>
            {firstRevision && (
              <RevisedNotice
                proposer={firstRevision.proposal.proposed_by}
                revised={firstRevision.revision}
                titles={titles(revisions.map(({ proposal }) => proposal.title))}
                multiple={revisions.length > 1}
                onShow={() => {
                  reveal.current = firstRevision.proposal.id;
                  firstRevision.revision.show();
                  setChosen([]);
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
    </div>
  );
}
