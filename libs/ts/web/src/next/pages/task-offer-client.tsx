"use client";

import { useTranslations } from "#translator";
import { useContext, useEffect, useRef, useState } from "react";
import { newIdempotencyKey, refusalText } from "../../shell/action-result";
import { HoldMove } from "../../shell/hold-move";
import type {
  OfferControls,
  OfferDraft,
  OfferMode,
} from "../../views/spaces/tasks/task-page/offer-dialog";
import { offerTaskAction } from "../actions/task-offer";
import { ConnectAi, type ConnectAiProps } from "./connect-ai-client";
import { networkResult } from "./network-result";
import type { OfferPerson } from "./task-offer-data";
import type { TaskSource } from "./task-session";
import { usePhone } from "./use-phone";
import { useReadOnReturn } from "./use-read-on-return";

export function useTaskOffer(
  { namespace, space, task }: TaskSource,
  refresh: () => void,
  enabled: boolean,
) {
  const t = useTranslations();
  const [draft, setDraft] = useState<OfferDraft>();
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<string>();
  const [sentTo, setSentTo] = useState<string>();
  const busy = useRef(false);
  const attempt = useRef<{ to: string; note: string; key: string }>(undefined);
  const holdMove = useContext(HoldMove);
  const draftOpen = draft !== undefined;
  useEffect(() => (draftOpen ? holdMove() : undefined), [draftOpen, holdMove]);
  useReadOnReturn(draftOpen, refresh);

  function close() {
    attempt.current = undefined;
    setDraft(undefined);
    setError(undefined);
  }

  function open(mode: OfferMode) {
    attempt.current = undefined;
    setDraft({ mode, note: "" });
    setError(undefined);
    setSentTo(undefined);
  }

  function update(next: OfferDraft) {
    if (next.person?.id !== draft?.person?.id) setError(undefined);
    setDraft(next);
  }

  async function send(person: OfferPerson, typed: string) {
    if (!enabled || busy.current) return;
    busy.current = true;
    setPending(true);
    setError(undefined);
    const note = typed.trim();
    const to = person.id;
    if (attempt.current?.to !== to || attempt.current.note !== note)
      attempt.current = { to, note, key: newIdempotencyKey() };
    const { key } = attempt.current;
    try {
      const result = await networkResult(() =>
        offerTaskAction({
          namespace,
          space,
          task,
          to,
          note,
          idempotencyKey: key,
        }),
      );
      if (result.ok) {
        close();
        setSentTo(result.value.waits_on?.name ?? person.name);
        refresh();
        return;
      }
      setError(
        refusalText(t, result) ??
          t("web.taskOffer.dialog.sendFailed", { brand: t("brand") }),
      );
      if (
        result.code !== "unavailable" &&
        result.code !== "idempotency.in_progress"
      ) {
        attempt.current = undefined;
        refresh();
      }
    } catch {
      setError(t("web.taskOffer.dialog.sendFailed", { brand: t("brand") }));
    } finally {
      busy.current = false;
      setPending(false);
    }
  }

  return {
    draft,
    pending,
    error,
    sentTo,
    open,
    close,
    update,
    send,
    retryPeople: refresh,
  } satisfies Omit<OfferControls, "mode" | "people">;
}

export function TaskOfferConnect(
  props: Omit<ConnectAiProps, "phone" | "route" | "refreshOnReturn">,
) {
  const phone = usePhone();
  return (
    <ConnectAi {...props} phone={phone} route="home" refreshOnReturn={false} />
  );
}
