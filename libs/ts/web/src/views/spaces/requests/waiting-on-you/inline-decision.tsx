"use client";

import { useTranslations } from "#translator";
import {
  AnswerOptions,
  type AnswerOptionsProps,
} from "@lorebay/ui/answer-options";
import { useFormats } from "@lorebay/ui/format";
import { Link } from "@lorebay/ui/link";
import { RequestChip } from "@lorebay/ui/request-chip";
import { WaitingHint } from "@lorebay/ui/waiting-card";
import { useRef, useState, type ReactNode } from "react";
import type { RouteNavigation } from "../../../../shell/route-navigation";
import {
  needsStepUp,
  type Decide,
  type Outcome,
  type Request,
} from "../request";
import {
  DecisionActions,
  DecisionEvidence,
  receiptVerbKey,
} from "./decision-view";
import css from "./decision-view.module.css";

interface InlineDecisionProps {
  request: Request;
  phone: boolean;
  shortcuts: boolean;
  onDecision: Decide;
  held?: Outcome;
  onUndo?: () => void;
  initialWrite?: boolean;
  initialForm?: number;
  override?: ReactNode;
  holdKeyboardPicks?: boolean;
  askerTint?: 1 | 2 | 3;
  answerLayout?: AnswerOptionsProps["layout"];
  phoneSummary?: boolean;
  chatHint?: string;
  dialog?: boolean;
  draft?: string;
  onDraftChange?: (draft: string) => void;
  navigation: RouteNavigation;
}

export function InlineDecision(props: InlineDecisionProps) {
  return <RequestDecision key={props.request.id} {...props} />;
}

function RequestDecision({
  request,
  phone,
  shortcuts,
  onDecision,
  held,
  onUndo,
  initialWrite,
  initialForm,
  override,
  askerTint,
  answerLayout,
  phoneSummary,
  chatHint,
  holdKeyboardPicks = false,
  dialog,
  draft: controlledDraft,
  onDraftChange,
  navigation,
}: InlineDecisionProps) {
  const t = useTranslations();
  const [refusal, setRefusal] = useState(false);
  const [localDraft, setLocalDraft] = useState("");
  const draft = controlledDraft ?? localDraft;
  const setDraft = onDraftChange ?? setLocalDraft;
  const [sending, setSending] = useState(false);
  const pending = useRef(false);
  const ownAnswer = {
    id: "own",
    label: t("web.requests.inlineDecision.writeOwnAnswer"),
    own: true as const,
  };
  function decide(...details: Parameters<Decide>) {
    if (pending.current) return;
    pending.current = true;
    setSending(true);
    setRefusal(false);
    async function send() {
      try {
        await onDecision(...details);
      } catch {
        setRefusal(true);
      } finally {
        pending.current = false;
        setSending(false);
      }
    }
    void send();
  }
  if (held)
    return (
      <p role="status" tabIndex={-1} data-decision-receipt="">
        {held.message ??
          t.rich("web.requests.decisionView.receiptLine", {
            verb: receiptVerbKey(held.verb),
            fallback: held.verb,
            hasAnswer: held.answer ? "yes" : "no",
            answer: held.answer,
            v: (chunks) => <bdi>{chunks}</bdi>,
          })}
        {onUndo && (
          <>
            {" "}
            ·{" "}
            <Link render={<button type="button" />} onClick={onUndo}>
              {t("web.requests.inlineDecision.undo")}
            </Link>
          </>
        )}
      </p>
    );
  if (override) return override;
  const actions =
    !needsStepUp(request) && request.options ? (
      <AnswerOptions
        variant="stacked"
        layout={answerLayout}
        phoneSummary={phoneSummary}
        shortcuts={shortcuts}
        options={
          request.optionOnly
            ? [...request.options]
            : [...request.options, ownAnswer]
        }
        disabled={sending}
        asker={{
          name: request.who ?? request.askerLabel ?? request.asker,
          bareName: request.who ?? request.asker,
          tint: askerTint,
        }}
        draft={request.optionOnly ? undefined : draft}
        onDraftChange={request.optionOnly ? undefined : setDraft}
        keepOpenOnPick
        initialState={
          !request.optionOnly && (draft || initialWrite)
            ? { kind: "editor", option: ownAnswer }
            : undefined
        }
        labels={{
          ownAnswerSubmit: t("web.requests.inlineDecision.sendAnswer"),
        }}
        onPick={({ option, text, keyboard }) => {
          decide(
            "Answered",
            text ?? option.label,
            (!keyboard || holdKeyboardPicks) && text === undefined,
            text === undefined ? { pickedOptionId: option.id } : undefined,
          );
        }}
      />
    ) : (
      <div className={css.actionRegion} data-phone={phone || undefined}>
        <DecisionActions
          request={request}
          phone={phone}
          stacked
          initialForm={initialForm}
          dialog={dialog}
          navigation={navigation}
          decide={decide}
        />
      </div>
    );
  return (
    <>
      {actions}
      {refusal && (
        <p role="alert">{t("web.requests.inlineDecision.sendFailed")}</p>
      )}
      <WaitingHint>{chatHint}</WaitingHint>
    </>
  );
}

export function InlineDecisionEvidence({
  request,
  navigation,
}: {
  request: Request;
  navigation: RouteNavigation;
}) {
  const { list } = useFormats();
  const terms = [request.payee, request.approvalPeriod].filter(
    (part): part is string => Boolean(part),
  );
  return (
    <>
      {request.blocking && <RequestChip kind={request.kind} blocking />}
      {!request.amount && (
        <DecisionEvidence request={request} navigation={navigation} />
      )}
      {request.amount && <span>{list(terms, "dot")}</span>}
    </>
  );
}
