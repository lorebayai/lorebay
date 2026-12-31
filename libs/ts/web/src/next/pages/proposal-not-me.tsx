"use client";

import { useTranslations } from "#translator";
import { useContext, useState } from "react";
import type {
  ProposalNotMe,
  ProposalNotMeControl,
} from "../../api/proposal-decision";
import { newIdempotencyKey, refusalText } from "../../shell/action-result";
import {
  TakeBackDialog,
  useNotMeMessages,
} from "../../views/spaces/requests/take-back-dialog";
import { notMeProposalAction } from "../actions/request";
import { HoldMove } from "../layouts/moved-address";
import { answerResult, useHeldNotes } from "./request-held";

type Proposal = { request: string; proposal: string; target: ProposalNotMe };

type Preview = Proposal & {
  selection?: string;
  items: string[];
  key: string;
  pending?: boolean;
  closing?: boolean;
  problem?: string;
  refused?: boolean;
};

export function useProposalNotMe({
  namespace,
  space,
  selection,
  enabled,
  phone,
  refresh,
}: {
  namespace?: string;
  space?: string;
  selection?: string;
  enabled: boolean;
  phone: boolean;
  refresh: () => void;
}) {
  const t = useTranslations();
  const words = useNotMeMessages();
  const heldNotes = useHeldNotes();
  const keepHold = useContext(HoldMove);
  const [preview, setPreview] = useState<Preview>();
  const [tracked, setTracked] = useState(selection);
  if (tracked !== selection) {
    setTracked(selection);
    setPreview(undefined);
  }
  const control: ProposalNotMeControl | undefined =
    enabled && namespace && space
      ? {
          refresh,
          keepHold,
          async run(request, proposal, target, until) {
            const phase =
              target.state === "held"
                ? "undo"
                : target.operation === "not_me_request" &&
                    target.mode === "hold"
                  ? "hold"
                  : "preview";
            const idempotencyKey = newIdempotencyKey();
            const send = () =>
              notMeProposalAction({
                namespace,
                space,
                request,
                proposal,
                target,
                phase,
                idempotencyKey,
              });
            const result =
              phase === "undo"
                ? (
                    await answerResult(() =>
                      heldNotes
                        .undo(proposal, until ?? 0, send, "lateNotMe")
                        .then(
                          (answer) =>
                            answer ?? {
                              ok: false as const,
                              code: "hold.ended",
                              messageKey:
                                "web.requests.heldAnswer.lateNotMe" as const,
                            },
                        ),
                    )
                  ).result
                : (await answerResult(send)).result;
            if (!result.ok) {
              refresh();
              return refusalText(t, result) ?? words.unavailable;
            }
            if (result.value.kind === "preview")
              setPreview({
                selection,
                request,
                proposal,
                target,
                items: result.value.items,
                key: newIdempotencyKey(),
              });
            else refresh();
          },
        }
      : undefined;
  async function confirm(current: Preview) {
    if (!control || !namespace || !space || current.pending || current.refused)
      return;
    setPreview({ ...current, pending: true, problem: undefined });
    const { request, proposal, target, items, key } = current;
    const { result } = await answerResult(() =>
      notMeProposalAction({
        namespace,
        space,
        request,
        proposal,
        target,
        phase: "confirm",
        preview: items,
        idempotencyKey: key,
      }),
    );
    setPreview((live) => {
      if (live?.key !== key) return live;
      if (!result.ok)
        return {
          ...current,
          refused: result.code !== "unavailable",
          problem: refusalText(t, result) ?? words.unavailable,
        };
      if (result.value.kind === "preview-changed")
        return {
          ...current,
          items: result.value.items ?? items,
          key: newIdempotencyKey(),
          refused: !result.value.items,
          problem: words.previewChanged,
        };
      return { ...current, closing: true };
    });
    if (!result.ok || result.value.kind === "write") refresh();
  }
  const dialog = preview && preview.selection === selection && (
    <TakeBackDialog
      effects={preview.items}
      phone={phone}
      open={!preview.closing}
      pending={preview.pending}
      confirmDisabled={!control || preview.refused}
      outcome={
        preview.problem
          ? { kind: "refused", message: preview.problem }
          : undefined
      }
      finalFocus={() =>
        document.querySelector<HTMLButtonElement>(
          `button[data-not-me-proposal="${CSS.escape(preview.proposal)}"]:not(:disabled)`,
        ) ??
        document.querySelector<HTMLElement>(
          "[data-review-heading], [data-pane-heading]",
        )
      }
      onConfirm={() => {
        void confirm(preview);
      }}
      onClose={() => {
        setPreview({ ...preview, closing: true });
      }}
      onOpenChangeComplete={(open) => {
        if (!open) setPreview((live) => (live?.closing ? undefined : live));
      }}
    />
  );
  return { control, dialog };
}
