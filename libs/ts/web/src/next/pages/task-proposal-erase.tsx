"use client";

import { Button } from "@lorebay/ui/button";
import { ConfirmDialog } from "@lorebay/ui/confirm-dialog";
import { Notice } from "@lorebay/ui/notice";
import { useTranslations } from "next-intl";
import { useRef, useState } from "react";

import { newIdempotencyKey, refusalText } from "../../shell/action-result";
import { ProposalEraseEffects } from "../../views/spaces/knowledge/editor/proposal-erase-effects";
import {
  eraseProposalAction,
  type EraseKnowledgePreview,
} from "../actions/knowledge";

export type TaskProposalErasure = {
  namespace: string;
  space: string;
  reader: string;
  names: Readonly<Record<string, string>>;
  labels: Readonly<Record<string, string>>;
  emailOffered: boolean;
};

export function TaskProposalErase({
  scope,
  proposal,
  phone,
  onErased,
}: {
  scope: TaskProposalErasure;
  proposal: string;
  phone: boolean;
  onErased: () => void;
}) {
  const t = useTranslations();
  const name = scope.names[proposal];
  const [open, setOpen] = useState(false);
  const [preview, setPreview] = useState<EraseKnowledgePreview>();
  const [error, setError] = useState<string>();
  const [changed, setChanged] = useState(false);
  const [pending, setPending] = useState(false);
  const attempt = useRef<string | undefined>(undefined);
  const typed = useRef("");
  const target = {
    namespace: scope.namespace,
    space: scope.space,
    reader: scope.reader,
    proposal,
  };
  const refused = t("web.knowledge.refusal.eraseProposal", {
    brand: t("brand"),
  });

  async function count() {
    setOpen(true);
    setPreview(undefined);
    setError(undefined);
    setChanged(false);
    setPending(true);
    attempt.current = newIdempotencyKey();
    try {
      const answer = await eraseProposalAction({
        ...target,
        confirm: false,
        idempotencyKey: newIdempotencyKey(),
      });
      if (answer.ok && answer.value.outcome === "preview")
        setPreview(answer.value);
      else setError(answer.ok ? refused : (refusalText(t, answer) ?? refused));
    } catch {
      setError(refused);
    } finally {
      setPending(false);
    }
  }

  async function erase() {
    if (pending || !preview || typed.current !== name || !attempt.current)
      return;
    setPending(true);
    setError(undefined);
    try {
      const answer = await eraseProposalAction({
        ...target,
        name: typed.current,
        confirmation: preview.confirmation,
        idempotencyKey: attempt.current,
        confirm: true,
      });
      if (!answer.ok) {
        setError(refusalText(t, answer) ?? refused);
      } else if (answer.value.outcome === "preview") {
        setPreview(answer.value);
        attempt.current = newIdempotencyKey();
        setChanged(true);
      } else {
        setOpen(false);
        onErased();
      }
    } catch {
      setError(refused);
    } finally {
      setPending(false);
    }
  }

  if (!name) return null;
  const brand = t("brand");
  return (
    <ConfirmDialog
      open={open}
      presentation={phone ? "sheet" : "dialog"}
      tone="danger"
      variant="type-to-confirm"
      trigger={
        <Button variant="secondary" size={phone ? "touch" : "sm"}>
          {t("web.knowledgeErase.eraseForGoodAction")}
        </Button>
      }
      title={t("web.knowledgeErase.eraseTitle")}
      consequences={<ProposalEraseEffects items={preview?.items} />}
      effectsNote={t("web.knowledgeErase.recallProposal", {
        email: scope.emailOffered ? "yes" : "no",
        brand,
      })}
      notice={
        error || changed ? (
          <Notice tone="danger" role="alert">
            {error ?? t("web.knowledgeErase.changed")}
          </Notice>
        ) : undefined
      }
      exactConfirmation
      confirmationText={name}
      confirmationLabel={t.rich("web.knowledgeErase.typeToConfirm", {
        name,
        value: (chunks) => <bdi>{chunks}</bdi>,
      })}
      onValueChange={(value) => {
        typed.current = value;
      }}
      mismatchMessage={t("web.knowledgeErase.mismatchMessage")}
      blockedLabel={t("web.knowledgeErase.eraseVerb")}
      confirmLabel={t("web.knowledgeErase.eraseVerb")}
      cancelLabel={t("web.knowledgeErase.keepProposal")}
      confirmDisabled={!preview}
      confirmLoading={pending}
      onConfirm={() => void erase()}
      onOpenChange={(next, event) => {
        if (next) void count();
        else if (pending || event.returnValue === "confirm") event.cancel();
        else setOpen(false);
      }}
    />
  );
}
