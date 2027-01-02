"use client";

import { useTranslations } from "#translator";
import type { WriteOutcome } from "@lorebay/ui/outcome-line";
import { useRef, useState } from "react";
import type { GoalRead } from "../../api/goals";
import {
  newIdempotencyKey,
  noAnswerKey,
  refusalText,
} from "../../shell/action-result";
import { useAppRefresh } from "../../shell/navigation";
import { MakeRepeat } from "../../views/spaces/goals/goal-page/goal-actions";
import type { Period } from "../../views/spaces/goals/new-goal/period-preview";
import { makeGoalStandingAction } from "../actions/goal";
import { plain } from "./goal-projection";

export function GoalMakeRepeat({
  namespaceId,
  spaceId,
  goal,
  today,
  confirmationWaits,
  phone,
  onClose,
}: {
  namespaceId: string;
  spaceId: string;
  goal: GoalRead;
  today: string;
  confirmationWaits: boolean;
  phone: boolean;
  onClose: () => void;
}) {
  const t = useTranslations();
  const refresh = useAppRefresh();
  const [busy, setBusy] = useState(false);
  const [outcome, setOutcome] = useState<WriteOutcome>();
  const attempt = useRef<{ period: Period; key: string }>(undefined);
  const failed: WriteOutcome = {
    kind: "failed",
    message: t("web.goalPages.actions.makeRepeatFailed", { brand: t("brand") }),
  };

  async function send(period: Period) {
    // An unanswered write is sent again with the same key, so it can't apply twice.
    if (attempt.current?.period !== period)
      attempt.current = { period, key: newIdempotencyKey() };
    setBusy(true);
    setOutcome(undefined);
    const answer = await makeGoalStandingAction({
      namespace: namespaceId,
      space: spaceId,
      goal: goal.id,
      period,
      idempotencyKey: attempt.current.key,
    }).catch(() => undefined);
    setBusy(false);
    if (answer?.ok) {
      refresh();
      onClose();
      return;
    }
    if (!answer || answer.code === "unavailable") {
      setOutcome({ kind: "failed", message: t(noAnswerKey) });
      return;
    }
    attempt.current = undefined;
    setOutcome({
      kind: "refused",
      message: refusalText(t, answer) ?? failed.message,
    });
    refresh();
  }

  return (
    <MakeRepeat
      context={goal.title}
      today={today}
      budget={goal.terms.budget ? plain(goal.terms.budget.words) : undefined}
      confirmationWaits={confirmationWaits}
      phone={phone}
      busy={busy}
      outcome={outcome}
      onClose={() => {
        if (!busy) onClose();
      }}
      onPeriodChange={() => {
        setOutcome(undefined);
      }}
      onConfirm={(period) => {
        if (!busy) void send(period);
      }}
    />
  );
}
