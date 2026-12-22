"use client";

import { OutcomeLine } from "@lorebay/ui/outcome-line";
import { WaitingCard } from "@lorebay/ui/waiting-card";

import { PageLink } from "../../views/spaces/outlines/task-live-view/panel-frame";
import { useDecisionCapture } from "../../views/spaces/requests/step-up/step-up-view";
import { TaskRequestPager } from "../../views/spaces/tasks/task-page/task-request-controls";
import {
  currentAction,
  decisionReceipt,
  readOnlyRequest,
  WaitingDock,
} from "../../views/spaces/tasks/task-page/task-waiting";
import {
  useTask,
  type TaskPageViewProps,
} from "../../views/spaces/tasks/task-page/use-task";

/** The task page's decision controls for one request, as a phone dock or a card. */
export function LiveRequest({
  variant,
  requestHref,
  ...props
}: TaskPageViewProps & {
  variant: "dock" | "card";
  requestHref?: string;
}) {
  const view = useTask(props, useDecisionCapture());
  const receipt = decisionReceipt(view);
  const action = currentAction(view);
  const waiting = action ?? (receipt ? undefined : readOnlyRequest(view));
  const pager =
    waiting && view.requestPager ? (
      <TaskRequestPager {...view.requestPager} phone={view.phone} />
    ) : undefined;
  if (!waiting && !receipt)
    return variant === "card" && requestHref ? (
      <p>
        <PageLink href={requestHref} navigate={props.navigate}>
          Open this request on the task
        </PageLink>
      </p>
    ) : null;
  return (
    <>
      {view.taskConflictNotice && (
        <OutcomeLine
          outcome={{
            kind: view.requestOutcomeKind ?? "refused",
            message: view.taskConflictNotice,
          }}
        />
      )}
      {variant === "dock" ? (
        <WaitingDock
          view={view}
          action={waiting}
          receipt={receipt}
          pager={pager}
          counted={Boolean(action)}
        />
      ) : (
        <WaitingCard action={waiting} receipt={receipt} pager={pager} />
      )}
    </>
  );
}
