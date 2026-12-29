import { StepUpView } from "../../requests/step-up/step-up-view";
import type { Ask } from "./model";
import { TaskApprovalControls } from "./task-request-controls";
import type { TaskView } from "./use-task";

export function ApprovalStepUp({ view }: { view: TaskView }) {
  const { approvalStepUp: stepUp } = view;
  if (!view.stepUp || !stepUp) return null;
  return (
    <StepUpView
      {...stepUp}
      onDecide={(intent) => {
        view.decideFocusedPayment(intent);
      }}
      navigation={view.navigation}
      webBase={view.webBase}
      onBackToTask={() => {
        view.setStepUp(false);
      }}
    />
  );
}

export function ApprovalControls({
  view,
  ask,
  initialDeclining,
  onCancelDecline,
}: {
  view: TaskView;
  ask: Ask;
  initialDeclining?: boolean;
  onCancelDecline?: () => void;
}) {
  return (
    <TaskApprovalControls
      view={view}
      ask={ask}
      initialDeclining={initialDeclining}
      onCancelDecline={onCancelDecline}
    />
  );
}
