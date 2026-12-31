"use client";

import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import { Dock } from "@lorebay/ui/dock";
import { OutcomeLine } from "@lorebay/ui/outcome-line";
import { WaitingCard, type WaitingAction } from "@lorebay/ui/waiting-card";

import { PageLink } from "../../views/spaces/outlines/task-live-view/panel-frame";
import { useDecisionCapture } from "../../views/spaces/requests/step-up/step-up-view";
import { Mark } from "../../views/spaces/tasks/task-page/frame";
import {
  ReadOnlyRequestDrafts,
  TaskRequestPager,
} from "../../views/spaces/tasks/task-page/task-request-controls";
import {
  currentAction,
  decisionReceipt,
  readOnlyRequest,
  WaitingDock,
} from "../../views/spaces/tasks/task-page/task-waiting";
import {
  useTask,
  type useTaskRequestDrafts,
  type TaskPageViewProps,
} from "../../views/spaces/tasks/task-page/use-task";

const noop = () => {};

// Focus left elsewhere on the page stays where the reader put it.
const takeFocus = (node: HTMLElement | null) => {
  const focused = document.activeElement;
  const panel = node?.closest("[data-canvas-overlay], [role=dialog]");
  if (focused === document.body || panel?.contains(focused)) node?.focus();
};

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
  onVerdict: () => false,
} as const;

/** The task page's decision controls for one request, as a phone dock or a card. */
export function LiveRequest({
  variant,
  requestHref,
  closed,
  drafts,
  ...props
}: Omit<TaskPageViewProps, keyof typeof unused> & {
  variant: "dock" | "card";
  requestHref?: string;
  drafts: ReturnType<typeof useTaskRequestDrafts>;
  /** Set once the open request stops waiting under the reader. */
  closed?: {
    id: string;
    title: string;
    asker: { name: string; bareName?: string };
    outcome?: string;
    close: () => void;
  };
}) {
  const view = useTask(
    { ...unused, ...props, keepClosedDrafts: true },
    useDecisionCapture(),
    drafts,
  );
  const t = useTranslations();
  const receipt = decisionReceipt(view);
  const draftFor = (id?: string, hide = false) => {
    const list = view.readOnlyRequestDrafts.filter((d) =>
      hide ? d.id === id : d.id !== id,
    );
    return list.length ? (
      <ReadOnlyRequestDrafts
        view={{ ...view, readOnlyRequestDrafts: list }}
        hideQuestion={hide}
      />
    ) : null;
  };
  // What the reader decided here stays theirs to read, and their own reply may
  // still be on its way when the request leaves.
  if (
    closed &&
    !view.requestPending &&
    !view.answerRecord &&
    !receipt &&
    !view.answerNote
  ) {
    const said =
      closed.outcome ??
      view.requestError ??
      t("web.tasks.taskPage.noLongerWaiting");
    const notice: WaitingAction = {
      id: closed.id,
      actor: (
        <Mark
          name={closed.asker.name}
          bareName={closed.asker.bareName}
          size="md"
        />
      ),
      title: closed.title,
      short: closed.title,
      heading: said,
      subtitle: said,
      // The sheet shows no heading, so it says it here too.
      hint: variant === "dock" ? said : undefined,
      openLabel: t("web.tasks.taskPage.viewAction"),
      actions: (
        <>
          {draftFor(closed.id, true)}
          {variant === "dock" && (
            <Button size="touch" onClick={closed.close}>
              {t("web.tasks.taskPage.closeAction")}
            </Button>
          )}
        </>
      ),
    };
    const closedCard =
      variant === "dock" ? (
        <Dock
          action={notice}
          open={props.decisionOpen ?? false}
          onOpenChange={(open) => {
            if (open) props.onDecisionOpenChange(true);
            else closed.close();
          }}
        />
      ) : (
        // The control that had focus is gone with the request.
        <div ref={takeFocus} tabIndex={-1} role="group" aria-label={said}>
          <WaitingCard action={notice} />
        </div>
      );
    return (
      <>
        {closedCard}
        {draftFor(closed.id)}
      </>
    );
  }
  const action = currentAction(view, t);
  const readOnly = !action && !receipt ? readOnlyRequest(view, t) : undefined;
  const cardId = (action ?? readOnly)?.id;
  const matched = cardId ? draftFor(cardId, true) : null;
  const unmatched = draftFor(cardId);
  const waiting =
    readOnly && matched
      ? {
          ...readOnly,
          actions: (
            <>
              {readOnly.actions}
              {matched}
            </>
          ),
        }
      : (action ?? readOnly);
  const pager =
    waiting && view.requestPager ? (
      <TaskRequestPager {...view.requestPager} phone={view.phone} />
    ) : undefined;
  if (!waiting && !receipt)
    return unmatched || (variant === "card" && requestHref) ? (
      <>
        {unmatched}
        {variant === "card" && requestHref && (
          <p>
            <PageLink href={requestHref} navigate={props.navigate}>
              {t("web.tasks.taskPage.openRequestOnTask")}
            </PageLink>
          </p>
        )}
      </>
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
      {unmatched}
    </>
  );
}
