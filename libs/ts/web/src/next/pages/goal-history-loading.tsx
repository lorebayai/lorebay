"use client";

import { GoalHistoryLoading } from "../../views/spaces/goals/goal-page/goal-history-view";
import { usePhone } from "./use-phone";

export function GoalHistoryPending() {
  return <GoalHistoryLoading phone={usePhone()} />;
}
