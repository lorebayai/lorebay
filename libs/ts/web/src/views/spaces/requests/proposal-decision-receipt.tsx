"use client";

import { Button } from "@lorebay/ui/button";
import { OutcomeLine } from "@lorebay/ui/outcome-line";
import { ProvenanceLine } from "@lorebay/ui/provenance-line";
import {
  useEffect,
  useEffectEvent,
  useRef,
  useState,
  useSyncExternalStore,
} from "react";
import type {
  ProposalDecision,
  ProposalNotMeControl,
} from "../../../api/proposal-decision";
import { relayProvenance } from "../../../relay-provenance";
import { isBrowserOffline } from "../../../shell/action-result";
import { useNotMeMessages } from "./take-back-dialog";
import css from "./proposal-decision-receipt.module.css";

function watchConnection(update: () => void) {
  window.addEventListener("online", update);
  window.addEventListener("offline", update);
  return () => {
    window.removeEventListener("online", update);
    window.removeEventListener("offline", update);
  };
}

export function ProposalDecisionReceipt({
  decision,
  proposalId,
  phone,
  control,
}: {
  decision: ProposalDecision;
  proposalId: string;
  phone: boolean;
  control?: ProposalNotMeControl;
}) {
  const words = useNotMeMessages();
  const offline = useSyncExternalStore(
    watchConnection,
    isBrowserOffline,
    () => false,
  );
  const [pending, setPending] = useState(false);
  const [failure, setFailure] = useState<string>();
  const [expired, setExpired] = useState<string>();
  const { relay, notMe: target } = decision;
  const channel = relayProvenance(
    decision.channel,
    relay?.attribution ?? undefined,
  );
  const hold = target?.state === "held" ? target.hold : undefined;
  const until = useRef<number | undefined>(undefined);
  const refresh = useEffectEvent(() => control?.refresh());
  const holdId = hold?.id;
  const remaining = hold
    ? Date.parse(hold.deadline) - Date.parse(hold.server_time)
    : undefined;
  const keepHold = control?.keepHold;
  useEffect(() => {
    if (holdId && expired !== holdId) return keepHold?.();
  }, [holdId, expired, keepHold]);
  useEffect(() => {
    if (!holdId || remaining === undefined) return;
    until.current = Date.now() + remaining;
    const timer = setTimeout(
      () => {
        setExpired(holdId);
        refresh();
      },
      Math.max(0, remaining),
    );
    return () => {
      clearTimeout(timer);
    };
  }, [holdId, remaining]);
  return (
    <div className={css.receipt} data-proposal-decision="">
      {channel && (
        <ProvenanceLine segments={[{ kind: "channel", text: channel }]} />
      )}
      {relay?.quote && (
        <ProvenanceLine
          className={css.quote}
          segments={[
            { kind: "text", text: words.said(relay.sponsor, relay.quote) },
          ]}
        />
      )}
      {hold && (
        <ProvenanceLine
          role="status"
          segments={[{ kind: "text", text: words.takenBack }]}
        />
      )}
      {control && target && (!hold || expired !== holdId) && (
        <Button
          className={phone ? css.phoneAction : undefined}
          data-not-me-proposal={proposalId}
          size={phone ? "touch" : "sm"}
          variant="ghost"
          disabled={offline}
          loading={pending}
          onClick={async () => {
            setFailure(undefined);
            setPending(true);
            try {
              setFailure(
                await control.run(
                  decision.requestId,
                  proposalId,
                  target,
                  hold ? until.current : undefined,
                ),
              );
            } finally {
              setPending(false);
            }
          }}
        >
          {hold ? words.undo : words.notMe}
        </Button>
      )}
      {failure && (
        <OutcomeLine outcome={{ kind: "failed", message: failure }} />
      )}
    </div>
  );
}
