import { Button } from "@lorebay/ui/button";
import type { Translate } from "@lorebay/ui/messages";
import type { WaitingAction } from "@lorebay/ui/waiting-card";
import type { ReactNode } from "react";
import type { Decide, Outcome, Request } from "../../requests/request";
import {
  InlineDecision,
  InlineDecisionEvidence,
} from "../../requests/waiting-on-you/inline-decision";

import type { RouteNavigation } from "../../../../shell/route-navigation";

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

const bdi = (chunks: ReactNode) => <bdi>{chunks}</bdi>;

export function waitingRequest(
  t: Translate,
  {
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
  }: WaitingRequestProps,
): WaitingAction {
  const review = goalChange
    ? t("web.goalPages.waiting.reviewChange")
    : t("web.goalPages.waiting.review");
  const payment = Boolean(request.amount);
  const summary =
    short ??
    (payment && request.payee
      ? t.rich("web.goalPages.waiting.paySummary", {
          payee: request.payee,
          amount: request.amount ?? "",
          v: bdi,
        })
      : request.target.title);
  const who = () => <bdi>{byline}</bdi>;
  return {
    id: request.id,
    heading: t("web.goalPages.waiting.heading"),
    actor,
    lead: goalChange
      ? who()
      : t.rich(
          payment
            ? "web.goalPages.waiting.asksToPay"
            : "web.goalPages.waiting.asks",
          { who },
        ),
    subtitle: t.rich("web.goalPages.waiting.ageAgo", {
      age: request.age,
      v: bdi,
    }),
    title: goalChange
      ? t.rich("web.goalPages.waiting.proposesChange", { who })
      : request.question,
    short: summary,
    openLabel:
      payment || onReview
        ? t("web.goalPages.waiting.review")
        : t("web.goalPages.waiting.answer"),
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
  claimText?: string;
  hideFigure?: boolean;
  phone: boolean;
  disabled?: boolean;
  onReview: () => void;
  onNotYet: () => void;
}

export function waitingConfirmation(
  t: Translate,
  {
    goal,
    agent,
    actor,
    byline,
    age,
    checkCount,
    unconfirmed,
    claimText,
    hideFigure,
    phone,
    disabled,
    onReview,
    onNotYet,
  }: WaitingConfirmationProps,
): WaitingAction {
  const size = phone ? "touch" : "lg";
  return {
    id: "confirm",
    heading: t("web.goalPages.waiting.heading"),
    actor,
    lead: agent
      ? t.rich("web.goalPages.waiting.reportsDone", {
          who: () => <bdi>{byline}</bdi>,
        })
      : undefined,
    subtitle:
      agent && age && hideFigure
        ? t.rich("web.goalPages.waiting.ageAgo", { age, v: bdi })
        : undefined,
    title: t.rich("web.goalPages.waiting.isGoalAchieved", { goal, v: bdi }),
    short: t("web.goalPages.waiting.isThisGoalAchieved"),
    figure:
      !hideFigure &&
      unconfirmed === 0 &&
      t.rich("web.goalPages.waiting.checksPassFigure", {
        count: checkCount,
        strong: (chunks) => (
          <strong>
            <bdi>{chunks}</bdi>
          </strong>
        ),
      }),
    detail:
      claimText ??
      (unconfirmed > 0
        ? t.rich("web.goalPages.waiting.agentSaysPass", {
            agent,
            count: unconfirmed,
            v: bdi,
          })
        : t("web.goalPages.waiting.confirmingCloses")),
    openLabel: t("web.goalPages.waiting.review"),
    actions: (
      <>
        {!phone && (
          <Button
            data-opens-decision=""
            size={size}
            disabled={disabled}
            onClick={onNotYet}
          >
            {t("web.goalPages.waiting.notYet")}
          </Button>
        )}
        <Button
          data-opens-decision=""
          size={size}
          variant="primary"
          disabled={disabled}
          onClick={onReview}
        >
          {unconfirmed
            ? t("web.goalPages.waiting.reviewChecksAndConfirm")
            : t("web.goalPages.waiting.confirmAchieved")}
        </Button>
        {phone && (
          <Button
            data-opens-decision=""
            size={size}
            disabled={disabled}
            onClick={onNotYet}
          >
            {t("web.goalPages.waiting.notYet")}
          </Button>
        )}
      </>
    ),
  };
}
