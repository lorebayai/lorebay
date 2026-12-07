"use client";

import { useContext } from "react";
import { FrameWebBase } from "../../../../shell/app-frame";
import {
  sceneRouteHref,
  sceneScopeKey,
  type SceneNavigation,
} from "../../../../shell/route-navigation";
import type { DatePickerProps } from "@lorebay/ui/date-picker";
import { GoalSetupView, cadences } from "./goal-setup-view";

type DateValue = NonNullable<DatePickerProps["value"]>;
type Cadence = (typeof cadences)[number];

export interface GoalDraft {
  title: string;
  outcome: string;
  due: DateValue;
  checks: readonly { wording: string; proof: string }[];
  constraints: string;
  cadence: Cadence;
  budget: number | null;
}

type Field = "title" | "outcome" | "due" | "checks" | "budget";
type FieldErrors = Partial<Record<Field, string>>;

export interface NewGoalViewProps extends SceneNavigation {
  space: string;
  today: string;
  phone: boolean;
  initial?: GoalDraft;
  context?: string;
  showSettings?: boolean;
  initialErrors?: FieldErrors;
  onClose: () => void;
  onSave: (draft: GoalDraft) => void;
}

export function NewGoalView(props: NewGoalViewProps) {
  const frameBase = useContext(FrameWebBase);
  if (
    !props.navigation.permissions?.has("write_content") ||
    !sceneRouteHref(props.webBase ?? frameBase, props, "goals")
  )
    return null;
  return <ScopedNewGoal key={sceneScopeKey(props)} {...props} />;
}

function ScopedNewGoal({
  navigation,
  space,
  today,
  phone,
  initial,
  context,
  showSettings,
  initialErrors,
  onClose,
  onSave,
}: NewGoalViewProps) {
  return (
    <GoalSetupView
      space={space}
      today={today}
      phone={phone}
      released={navigation.released}
      owner=""
      members={[]}
      initial={initial}
      context={context}
      requireFutureDue
      showSettings={showSettings}
      initialErrors={
        initialErrors && {
          name: initialErrors.title,
          outcome: initialErrors.outcome,
          due: initialErrors.due,
          check: initialErrors.checks,
          budget: initialErrors.budget,
        }
      }
      onClose={onClose}
      onAction={(goal, fields) => {
        if (!fields.due) return;
        onSave({
          title: goal.name,
          outcome: goal.outcome,
          checks: fields.checks,
          due: fields.due,
          constraints: goal.constraints,
          cadence: cadences.find((value) => value === goal.cadence) ?? "Weekly",
          budget: goal.budget ?? null,
        });
      }}
    />
  );
}
