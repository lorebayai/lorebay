"use client";

import { Button } from "@lorebay/ui/button";
import { Dock } from "@lorebay/ui/dock";
import { OutcomeLine } from "@lorebay/ui/outcome-line";
import { WaitingCard, type WaitingAction } from "@lorebay/ui/waiting-card";

import { PageLink } from "../../views/spaces/outlines/task-live-view/panel-frame";
import { useDecisionCapture } from "../../views/spaces/requests/step-up/step-up-view";
import { Mark } from "../../views/spaces/tasks/task-page/frame";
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

const noop = () => {};

/** The props only the task page's result, review and history use. */
const unused = {
  layout: "page",
  version: 0,
  stale: false,
  tab: "result",
  documents: [],
  reviewers: [],
  planSheet: "",
  onTabChange: noop,
  onPreviewFileChange: noop,
  onResultFileChange: noop,
  onVersionChange: noop,
  onChapterChange: noop,
  onDialogChange: noop,
  onStepUpChange: noop,
  onLatest: noop,
  onReview: noop,
  onCancel: noop,
  onVerdict: () =>
    Promise.resolve({ ok: false, error: "Review this result on the task." }),
} as const;

/** The task page's decision controls for one request, as a phone dock or a card. */
export function LiveRequest({
  variant,
  requestHref,
  closed,
  ...props
}: Omit<TaskPageViewProps, keyof typeof unused> & {
  variant: "dock" | "card";
  requestHref?: string;
  /** Set once the open request stops waiting, or changes, under the reader. */
  closed?: { id: string; title: string; asker: string; close: () => void };
}) {
  const view = useTask({ ...unused, ...props }, useDecisionCapture());
  const receipt = decisionReceipt(view);
  // What the reader decided here stays theirs to read.
  if (closed && !view.answerRecord && !receipt) {
    const notice: WaitingAction = {
      id: closed.id,
      actor: <Mark name={closed.asker} size="md" />,
      title: closed.title,
      short: closed.title,
      heading: "No longer waiting",
      subtitle: "No longer waiting",
      // The sheet shows no heading, so it says it here too.
      hint: variant === "dock" ? "No longer waiting" : undefined,
      openLabel: "View",
      actions:
        variant === "dock" ? (
          <Button size="touch" onClick={closed.close}>
            Close
          </Button>
        ) : null,
    };
    return variant === "dock" ? (
      <Dock
        action={notice}
        open
        onOpenChange={(open) => {
          if (!open) closed.close();
        }}
      />
    ) : (
      <WaitingCard action={notice} />
    );
  }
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
