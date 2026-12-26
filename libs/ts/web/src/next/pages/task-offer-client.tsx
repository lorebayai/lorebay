"use client";

import { useTranslations } from "#translator";
import { useRef, useState } from "react";
import { newIdempotencyKey, refusalText } from "../../shell/action-result";
import type { OfferControls } from "../../views/spaces/tasks/task-page/offer-dialog";
import { offerTaskAction } from "../actions/task-offer";
import { ConnectAi, type ConnectAiProps } from "./connect-ai-client";
import { networkResult } from "./network-result";
import type { OfferPerson } from "./task-offer-data";
import type { TaskSource } from "./task-session";
import { usePhone } from "./use-phone";

export function useTaskOffer(
  { namespace, space, task }: TaskSource,
  refresh: () => void,
) {
  const t = useTranslations();
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<string>();
  const [sentTo, setSentTo] = useState<string>();
  const busy = useRef(false);
  const attempt = useRef<{ to: string; note: string; key: string }>(undefined);

  async function send(person: OfferPerson, typed: string) {
    if (busy.current) return false;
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
        attempt.current = undefined;
        setSentTo(result.value.waits_on?.name ?? person.name);
        refresh();
        return true;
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
      return false;
    } catch {
      setError(t("web.taskOffer.dialog.sendFailed", { brand: t("brand") }));
      return false;
    } finally {
      busy.current = false;
      setPending(false);
    }
  }

  return {
    pending,
    error,
    sentTo,
    reset: () => {
      setError(undefined);
      setSentTo(undefined);
    },
    send,
    retryPeople: refresh,
  } satisfies Omit<OfferControls, "mode" | "people">;
}

export function TaskOfferConnect(
  props: Omit<ConnectAiProps, "phone" | "route">,
) {
  const phone = usePhone();
  return <ConnectAi {...props} phone={phone} route="home" />;
}
