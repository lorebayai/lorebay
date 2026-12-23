import { Button } from "@lorebay/ui/button";
import type { WaitingAction } from "@lorebay/ui/waiting-card";
import type { ReactNode } from "react";
import type { Decide, Outcome, Request } from "../../requests/request";
import {
  InlineDecision,
  InlineDecisionEvidence,
} from "../../requests/waiting-on-you/inline-decision";

import type { RouteNavigation } from "../../../../shell/route-navigation";
import { LtrValue } from "@lorebay/ui/ltr-value";

interface WaitingRequestProps {
  navigation: RouteNavigation;
  request: Request;
  actor: ReactNode;
  byline: ReactNode;
  tint?: 1 | 2 | 3;
  phone: boolean;
  shortcuts: boolean;
  onDecision: Decide;
  held?: Outcome;
  onUndo?: () => void;
  onReview?: () => void;
  goalChange?: boolean;
  initialWrite?: boolean;
  initialForm?: number;
  short?: string;
  detail?: ReactNode;
  chatHint?: string;
}

export function waitingRequest({
  navigation,
  request,
  actor,
  byline,
  tint,
  phone,
  shortcuts,
  onDecision,
  held,
  onUndo,
  onReview,
  goalChange,
  initialWrite,
  initialForm,
  short,
  detail,
  chatHint,
}: WaitingRequestProps): WaitingAction {
  const review = goalChange ? "Review the change" : "Review";
  const payment = Boolean(request.amount);
  const summary =
    short ??
    (payment && request.payee
      ? `Pay ${request.payee} ${request.amount ?? ""}?`
      : request.target.title);
  const verb = goalChange
    ? "proposes a change"
    : payment
      ? "asks to pay"
      : "asks";
  return {
    id: request.id,
    actor,
    lead: (
      <>
        {byline}
        {!goalChange && ` ${verb}`}
        <br />
        <LtrValue>{request.age} ago</LtrValue>
      </>
    ),
    title: goalChange ? <>{byline} proposes a change</> : request.question,
    short: summary,
    openLabel: payment || onReview ? "Review" : "Answer",
    openDirect: onReview,
    figure: payment && (
      <>
        <strong>{request.amount}</strong> {request.payee}
      </>
    ),
    detail:
      detail ??
      (!onReview && (
        <InlineDecisionEvidence request={request} navigation={navigation} />
      )),
    actions: (
      <InlineDecision
        navigation={navigation}
        key={request.id}
        request={payment ? { ...request, payee: undefined } : request}
        phone={phone}
        shortcuts={shortcuts}
        onDecision={onDecision}
        held={held}
        onUndo={onUndo}
        initialWrite={initialWrite}
        initialForm={initialForm}
        override={
          onReview && (
            <Button
              data-opens-decision=""
              variant="primary"
              size={phone ? "touch" : "lg"}
              onClick={onReview}
            >
              {review}
            </Button>
          )
        }
        askerTint={tint}
      />
    ),
    hint: held ? undefined : chatHint,
  };
}

interface WaitingConfirmationProps {
  goal: string;
  agent: string;
  actor: ReactNode;
  byline: ReactNode;
  age?: string;
  checkCount: number;
  unconfirmed: number;
  phone: boolean;
  onReview: () => void;
  onNotYet: () => void;
}

export function waitingConfirmation({
  goal,
  agent,
  actor,
  byline,
  age,
  checkCount,
  unconfirmed,
  phone,
  onReview,
  onNotYet,
}: WaitingConfirmationProps): WaitingAction {
  const size = phone ? "touch" : "lg";
  return {
    id: "confirm",
    actor,
    lead: agent ? (
      <>
        {byline} reports done
        {age && (
          <>
            <br />
            <LtrValue>{age} ago</LtrValue>
          </>
        )}
      </>
    ) : undefined,
    title: `Is ${goal} achieved?`,
    short: "Is this goal achieved?",
    figure: unconfirmed === 0 && (
      <>
        <strong>
          <LtrValue>
            {checkCount} of {checkCount}
          </LtrValue>
        </strong>{" "}
        checks pass
      </>
    ),
    detail:
      unconfirmed > 0
        ? `${agent} says ${String(unconfirmed)} ${unconfirmed === 1 ? "check passes. Review it" : "checks pass. Review them"} to confirm.`
        : "Confirming closes the goal.",
    openLabel: "Review",
    actions: (
      <>
        <Button
          data-opens-decision=""
          size={size}
          variant="primary"
          onClick={onReview}
        >
          {unconfirmed ? "Review checks & confirm" : "Confirm achieved"}
        </Button>
        <Button data-opens-decision="" size={size} onClick={onNotYet}>
          Not yet…
        </Button>
      </>
    ),
  };
}
