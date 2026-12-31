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
import { networkResult } from "./network-result";
import { useDecisionOutcomes } from "./request-held";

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
  const decisions = useDecisionOutcomes(namespace ?? "");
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
          locked: decisions.locked,
          async run(request, proposal, target) {
            if (decisions.locked(request)) return;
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
              phase === "preview"
                ? await networkResult(send)
                : await decisions.run(request, idempotencyKey, send);
            if (!result || result === "accepted") {
              refresh();
              return;
            }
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
    if (
      !control ||
      !namespace ||
      !space ||
      current.pending ||
      current.refused ||
      decisions.locked(current.request)
    )
      return;
    setPreview({ ...current, pending: true, problem: undefined });
    const { request, proposal, target, items, key } = current;
    const idempotencyKey = newIdempotencyKey();
    const result = await decisions.run(
      request,
      idempotencyKey,
      () =>
        notMeProposalAction({
          namespace,
          space,
          request,
          proposal,
          target,
          phase: "confirm",
          preview: items,
          idempotencyKey,
        }),
      `not-me:proposal:${proposal}`,
    );
    setPreview((live) => {
      if (live?.key !== key) return live;
      if (!result || result === "accepted")
        return { ...current, closing: result === "accepted" };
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
    if (
      !result ||
      result === "accepted" ||
      !result.ok ||
      result.value.kind === "write"
    )
      refresh();
  }
  const dialog = preview && preview.selection === selection && (
    <TakeBackDialog
      effects={preview.items}
      phone={phone}
      open={!preview.closing}
      pending={preview.pending || decisions.locked(preview.request)}
      confirmDisabled={!control || preview.refused}
      outcome={
        decisions.outcome(`not-me:proposal:${preview.proposal}`) ??
        (preview.problem
          ? { kind: "refused", message: preview.problem }
          : undefined)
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
