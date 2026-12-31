import { personFirstName } from "@lorebay/ui/person-initials";
import { useTranslations } from "#translator";
import { useFormats } from "@lorebay/ui/format";
import type { Translate } from "@lorebay/ui/messages";
import { longAge } from "../tasks-list/task-appearance";
import { Button } from "@lorebay/ui/button";
import {
  Disclosure,
  DisclosurePanel,
  DisclosureTrigger,
} from "@lorebay/ui/disclosure";
import { Dock } from "@lorebay/ui/dock";
import { OutcomeLine } from "@lorebay/ui/outcome-line";
import { PhoneSheet, PhoneSheetContent } from "@lorebay/ui/phone-sheet";
import { harnessNamedBy, resolveHarness } from "@lorebay/ui/harness-logo";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import { followRouteLink } from "../../../../shell/route-navigation";
import { TaskLink as Link } from "./frame";
import { Agent } from "@lorebay/ui/space-list";
import {
  WaitingCard,
  WaitingNotice,
  type DecisionReceipt,
  type WaitingAction,
} from "@lorebay/ui/waiting-card";
import { useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { Controls } from "./decision";
import {
  AskForReview,
  AskSponsorDialog,
  SponsorQuestionAction,
} from "./decision-dialogs";
import { Mark, Name, useTaskActor } from "./frame";
import { isAskForReader, isUnrequestedDelivery, offerWords } from "./model";
import { QuestionDetails } from "./request-details";
import { Facts } from "./task-facts";
import { AsksCount } from "./result-page";
import { showsReviewBar, showsReviewDock } from "./review-bar";
import { ChecksSummary } from "./tested-popover";
import {
  QuestionFallback,
  ReadOnlyTaskRequestDetail,
  TaskQuestionControls,
} from "./task-request-controls";
import { PhoneAskHeader } from "./phone-task-screen";
import type { SponsorQuestionTopic, TaskView } from "./use-task";
import css from "./page.module.css";

function RequestKeyLink({
  ask,
  view,
}: {
  ask: { requestKey?: string; requestHref?: string };
  view: TaskView;
}) {
  if (!ask.requestKey || !ask.requestHref) return null;
  const href = ask.requestHref;
  return (
    <Link
      href={href}
      onClick={(event) => {
        followRouteLink(event, href, view.navigate);
      }}
    >
      {ask.requestKey}
    </Link>
  );
}

function retryLine({ content, scene }: TaskView) {
  return (
    <span className={css.barLine}>
      {content.failed?.retrySummary ?? content.failed?.needs ?? scene.title}
    </span>
  );
}

export function AskSponsor({
  view,
  topic,
  label,
}: {
  view: TaskView;
  topic: SponsorQuestionTopic;
  label: string;
}) {
  const [open, setOpen] = useState(false);
  const [sent, setSent] = useState(false);
  const t = useTranslations();
  const retry = topic === "retry";
  const message = t("web.tasks.taskPage.questionSentTo", {
    sponsor: view.scene.sponsor,
  });
  const showQuestion = () => {
    setOpen(true);
  };
  const action = (
    <SponsorQuestionAction
      size={view.buttonSize}
      variant={retry ? "primary" : "ghost"}
      label={label}
      receipt={sent ? message : undefined}
      onClick={sent ? undefined : showQuestion}
    />
  );
  return (
    <>
      {retry && !view.phone ? (
        <WaitingNotice heading={t("web.tasks.nextStep")} label={label}>
          {action}
        </WaitingNotice>
      ) : (
        action
      )}
      {open && (
        <AskSponsorDialog
          phone={view.phone}
          sponsor={view.scene.sponsor}
          subject={label}
          onClose={() => {
            setOpen(false);
          }}
          onSend={(words) => {
            view.askSponsor(topic, words);
            setOpen(false);
            setSent(true);
          }}
        />
      )}
    </>
  );
}

export function DeliveredActs({ view }: { view: TaskView }) {
  const canRequestReview = view.canRequestReview && view.reviewers.length > 0;
  if (
    view.stale ||
    view.version !== view.latestVersion ||
    !isUnrequestedDelivery(view.scene) ||
    !canRequestReview ||
    view.verdict ||
    view.reviewer
  )
    return null;
  return (
    <div className={css.noReview}>
      <div className={css.acts} data-phone={view.phone || undefined}>
        <AskForReview
          phone={view.phone}
          reviewers={view.reviewers}
          onSelect={view.askForReview}
          initialOpen={view.mode === "reviewers"}
        />
      </div>
    </div>
  );
}

export function AcceptanceAuthorityNotice({ view }: { view: TaskView }) {
  const t = useTranslations();
  const { ask, viewer } = view.scene;
  const alsoDecides =
    !view.historyRequest &&
    !view.verdict &&
    view.supplementVerdicts &&
    ask?.kind === "verdict" &&
    Boolean(ask.answerer) &&
    !isAskForReader(ask, viewer);
  const canRequestReview = view.canRequestReview && view.reviewers.length > 0;
  const deliveredShown =
    !view.stale &&
    view.version === view.latestVersion &&
    isUnrequestedDelivery(view.scene) &&
    (view.canAccept || view.canRequestChanges || canRequestReview) &&
    !view.verdict &&
    !view.reviewer &&
    !view.compareOpen;
  if (alsoDecides)
    return (
      <WaitingNotice heading={t("web.tasks.alsoDecide")}>
        {!view.canAccept && view.acceptanceAuthority && (
          <p>{view.acceptanceAuthority}</p>
        )}
        <Button
          data-review-open=""
          variant="secondary"
          size={view.buttonSize}
          onClick={() => {
            view.openReview();
          }}
        >
          {t("web.tasks.taskReview.reviewAct")}
        </Button>
      </WaitingNotice>
    );
  if (
    view.historyRequest ||
    view.stale ||
    !view.canDecideResult ||
    view.canAccept ||
    !view.acceptanceAuthority ||
    view.scene.status === "accepted" ||
    view.verdict === "accepted" ||
    view.decisionAsk?.kind === "verdict" ||
    deliveredShown
  )
    return null;
  return (
    <WaitingNotice heading={t("web.tasks.taskReview.acceptingResultHeading")}>
      <p>{view.acceptanceAuthority}</p>
    </WaitingNotice>
  );
}

export function NoReviewerNotice({ view }: { view: TaskView }) {
  if (!view.scene.noReviewerReason) return null;
  return <p className={css.noReview}>{view.scene.noReviewerReason}</p>;
}

export function decisionReceipt(view: TaskView): DecisionReceipt | undefined {
  return view.receipt
    ? {
        text: view.receipt,
        onUndo: view.undoable ? view.undo : undefined,
      }
    : undefined;
}

export function readOnlyRequest(
  view: TaskView,
  t: Translate,
): WaitingAction | undefined {
  const { ask, viewer } = view.scene;
  if (
    view.historyRequest ||
    (ask?.kind !== "answer" &&
      ask?.kind !== "approval" &&
      ask?.kind !== "verdict")
  )
    return undefined;
  const first = personFirstName(ask.answerer ?? "") || undefined;
  const question = ask.kind === "answer";
  const forReader = isAskForReader(ask, viewer);
  const elsewhere = Boolean(ask.answerer && !forReader);
  const unavailableReason = view.embedded && view.unavailableReason;
  const age = longAge(ask.age) ?? ask.age;
  const compactOtherParty = view.embedded && elsewhere && !unavailableReason;
  const heading =
    ask.blocking === false
      ? forReader
        ? view.availability === "read-only"
          ? t(
              ask.kind === "answer"
                ? "web.tasks.openQuestionReadOnly"
                : "web.tasks.openRequestReadOnly",
            )
          : t(
              ask.kind === "answer"
                ? "web.tasks.openQuestionViewOnly"
                : "web.tasks.openRequestViewOnly",
            )
        : t(
            ask.kind === "answer"
              ? "web.tasks.openQuestion"
              : "web.tasks.openRequest",
          )
      : forReader
        ? t(
            view.availability === "read-only"
              ? "web.tasks.taskPage.waitingOnYouReadOnly"
              : "web.tasks.taskPage.waitingOnYouViewOnly",
          )
        : first
          ? question && elsewhere
            ? t("web.tasks.taskPage.waitingOnPersonAnswersHere", {
                name: first,
              })
            : t("web.tasks.taskReview.waitingOnPerson", { name: first })
          : t("web.tasks.taskPage.waitingForDecision");
  const subtitle =
    ask.blocking === false
      ? forReader
        ? view.availability === "read-only"
          ? t(
              ask.kind === "answer"
                ? "web.tasks.openQuestionReadOnly"
                : "web.tasks.openRequestReadOnly",
            )
          : t(
              ask.kind === "answer"
                ? "web.tasks.openQuestionViewOnly"
                : "web.tasks.openRequestViewOnly",
            )
        : t(
            ask.kind === "answer"
              ? "web.tasks.openQuestion"
              : "web.tasks.openRequest",
          )
      : forReader
        ? t(
            view.availability === "read-only"
              ? "web.tasks.taskPage.readOnly"
              : "web.tasks.taskPage.viewOnly",
          )
        : first
          ? t("web.tasks.taskReview.waitingOnPerson", { name: first })
          : t("web.tasks.taskPage.waitingForDecision");
  return {
    id: ask.id,
    actor: compactOtherParty ? (
      <RecordWaitingMark name={ask.who} harness={ask.harness} />
    ) : (
      <Mark name={ask.who} bareName={ask.bareName} size="md" />
    ),
    lead: t.rich("web.tasks.taskPage.askLeadLine", {
      kind: ask.kind,
      verb: ask.verb,
      hasOrigin: !unavailableReason && (ask.requestKey || age) ? "yes" : "no",
      hasReq: ask.requestKey && ask.requestHref ? "yes" : "no",
      hasAfterReq: age ? "yes" : "no",
      hasFrom: "no",
      hasAge: age ? "yes" : "no",
      age: age ?? "",
      who: () =>
        compactOtherParty ? (
          <MarkedName name={ask.name ?? ask.who} harness={ask.harness} />
        ) : (
          <Name
            name={ask.who}
            bareName={ask.bareName}
            label={ask.name}
            harness={ask.harness}
          />
        ),
      origin: (chunks) => <small className={css.actionOrigin}>{chunks}</small>,
      req: () => <RequestKeyLink ask={ask} view={view} />,
      from: () => null,
      ageTag: (chunks) => <bdi>{chunks}</bdi>,
    }),
    heading,
    subtitle,
    title: ask.title,
    short: ask.short,
    openLabel: t("web.tasks.taskPage.viewAction"),
    actions: compactOtherParty ? (
      <ReadOnlyTaskRequestDetail
        ask={ask}
        compact
        unavailableReason={false}
        availability={view.availability}
      />
    ) : null,
    hint: compactOtherParty ? ask.meanwhile : undefined,
    detail: !compactOtherParty ? (
      <ReadOnlyTaskRequestDetail
        ask={ask}
        unavailableReason={unavailableReason}
        availability={view.availability}
        age={age}
      />
    ) : undefined,
  };
}

// The mark beside this name is hidden, so the name says the tool.
function MarkedName({ name, harness }: { name: string; harness?: string }) {
  return (
    <>
      {name}
      {harness && !harnessNamedBy(name, harness) && (
        <VisuallyHidden>, {resolveHarness(harness).name}</VisuallyHidden>
      )}
    </>
  );
}

function RecordWaitingMark({
  name,
  harness,
}: {
  name: string;
  harness?: string;
}) {
  const actor = useTaskActor(name);
  return harness ? (
    <span aria-hidden="true">
      <Agent name={name} harness={harness} tint={actor?.tint} />
    </span>
  ) : (
    <Mark name={name} size="md" />
  );
}

export function currentAction(
  view: TaskView,
  t: Translate,
  options?: { initialDeclining?: boolean; onLeave?: () => void },
): WaitingAction | undefined {
  if (view.historyRequest) return undefined;
  const ask = view.decisionAsk;
  const prompt = view.phone && !view.scene.ask ? view.quietPrompt : undefined;
  if (prompt) {
    const heading = t("web.tasks.continueInChat");
    return {
      id: "quiet-prompt",
      heading,
      offer: true,
      title: view.scene.title,
      short: view.scene.agent,
      actor: <Mark name={view.scene.agent} size="md" />,
      subtitle: heading,
      openLabel: t("web.tasks.taskReview.copyPromptForAgent", {
        agent: view.scene.agent,
      }),
      copyText: prompt,
      actions: null,
    };
  }
  if (!ask) return undefined;
  const meanwhile =
    view.embedded && ask.kind === "answer" ? ask.meanwhile : undefined;
  const chatHint =
    !view.answerRecord && view.mode === "ask" ? ask.chatHint : undefined;
  const age = view.embedded ? (longAge(ask.age) ?? ask.age) : ask.age;
  const waitingOnReviewer =
    ask.kind === "verdict" && view.embedded
      ? (view.waitingOnReviewer ??
        (!view.canAnswer && ask.answerer
          ? t("web.tasks.taskReview.waitingOnPersonAlsoDecide", {
              name: personFirstName(ask.answerer),
            })
          : undefined))
      : ask.kind === "verdict" && (!view.canAccept || !view.canAnswer)
        ? (view.waitingOnReviewer ??
          (!view.canAnswer
            ? t("web.tasks.taskReview.waitingForReviewer")
            : undefined))
        : undefined;
  const heading =
    view.answerRecord && !view.undoable
      ? t(
          ask.kind === "approval"
            ? "web.tasks.taskPage.decisionRecorded"
            : "web.tasks.taskPage.answeredVerb",
        )
      : ask.kind === "prompt"
        ? offerWords(t, view.scene.kind)
        : ask.blocking === false
          ? t(
              ask.kind === "answer"
                ? "web.tasks.openQuestion"
                : "web.tasks.openRequest",
            )
          : (waitingOnReviewer ?? t("web.tasks.taskReview.waitingOnYou"));
  return {
    id: ask.id,
    actor: view.embedded ? (
      <RecordWaitingMark name={ask.who} harness={ask.harness} />
    ) : (
      <Mark name={ask.who} bareName={ask.bareName} size="md" />
    ),
    lead: t.rich("web.tasks.taskPage.askLeadLine", {
      kind:
        ask.kind === "approval" ||
        ask.kind === "answer" ||
        ask.kind === "verdict"
          ? ask.kind
          : "other",
      verb: ask.verb,
      hasOrigin: ask.requestKey || ask.from || age ? "yes" : "no",
      hasReq: ask.requestKey && ask.requestHref ? "yes" : "no",
      hasAfterReq: ask.from || age ? "yes" : "no",
      hasFrom: ask.from ? "yes" : "no",
      hasAge: age ? "yes" : "no",
      age: age ?? "",
      who: () =>
        view.embedded ? (
          <MarkedName name={ask.name ?? ask.who} harness={ask.harness} />
        ) : (
          <Name
            name={ask.who}
            bareName={ask.bareName}
            label={ask.name}
            harness={ask.harness}
          />
        ),
      origin: (chunks) => <small className={css.actionOrigin}>{chunks}</small>,
      req: () => <RequestKeyLink ask={ask} view={view} />,
      from: () =>
        ask.from ? <Link href={ask.from.href}>{ask.from.title}</Link> : null,
      ageTag: (chunks) => <bdi>{chunks}</bdi>,
    }),
    title:
      ask.kind === "verdict" && view.embedded && view.mode === "changes" ? (
        t("web.tasks.taskReview.whatShouldChange")
      ) : ask.kind === "verdict" && view.embedded && view.mode === "decline" ? (
        t("web.tasks.taskReview.declineThisResult")
      ) : ask.kind === "answer" && !view.embedded ? (
        <QuestionDetails ask={ask} answer={view.answerRecord?.words}>
          <q>{ask.title}</q>
        </QuestionDetails>
      ) : ask.kind === "approval" ? (
        <q>{ask.title}</q>
      ) : (
        ask.title
      ),
    settled: Boolean(view.answerRecord && !view.undoable),
    heading,
    offer: ask.kind === "prompt",
    short: ask.short,
    hint:
      meanwhile && chatHint ? (
        <>
          {meanwhile}
          <br />
          {chatHint}
        </>
      ) : ask.note ? (
        <span dir="auto">{ask.note}</span>
      ) : (
        (meanwhile ?? chatHint)
      ),
    openLabel:
      view.answerRecord?.due !== undefined
        ? t("web.tasks.taskPage.undoOrViewAnswer")
        : view.answerRecord
          ? t("web.tasks.taskPage.viewDecision")
          : ask.act,
    subtitle:
      view.answerRecord && !view.undoable
        ? t(
            ask.kind === "approval"
              ? "web.tasks.taskPage.decisionRecorded"
              : "web.tasks.taskPage.answeredVerb",
          )
        : ask.kind === "prompt"
          ? view.scene.kind === "failed"
            ? retryLine(view)
            : heading
          : waitingOnReviewer,
    actions: (
      <Controls
        view={view}
        ask={ask}
        initialDeclining={options?.initialDeclining}
        onLeave={() => {
          if (options?.onLeave) options.onLeave();
          else view.openDecision(false);
        }}
      />
    ),
  };
}

function reviewBarAction(
  view: TaskView,
  t: Translate,
): WaitingAction | undefined {
  const ask = view.decisionAsk;
  if (!ask || ask.kind !== "verdict") return undefined;
  return {
    id: ask.id,
    actor: <Mark name={ask.who} size="md" />,
    title: ask.title,
    heading: t("web.tasks.taskReview.waitingOnYou"),
    short: ask.title,
    subtitle: t.rich("web.tasks.taskPage.reviewBarLine", {
      hasAge: ask.age ? "yes" : "no",
      age: ask.age ?? "",
      who: () => <Name name={ask.who} label={ask.name} harness={ask.harness} />,
      ageTag: (chunks) => <bdi>{chunks}</bdi>,
    }),
    openLabel: t("web.tasks.taskReview.reviewAct"),
    actions: (
      <>
        <AsksCount view={view} />
        <ChecksSummary view={view} />
        <Button
          variant="primary"
          size={view.buttonSize}
          data-review-open=""
          onClick={() => {
            view.openReview();
          }}
        >
          {t("web.tasks.taskReview.reviewAct")}
        </Button>
      </>
    ),
  };
}

/** What waits on the reader, in one row under the title, where a result is the page. */
export function ReviewStrip({
  view,
  action,
  receipt,
  pager,
  retry,
}: {
  view: TaskView;
  action?: WaitingAction;
  receipt?: DecisionReceipt;
  pager?: ReactNode;
  retry?: ReactNode;
}) {
  const t = useTranslations();
  if (view.historyRequest) return null;
  const inlineDecision =
    view.decisionAsk?.kind === "verdict" &&
    view.canDecideResult &&
    !view.compareOpen;
  const bar =
    !inlineDecision && showsReviewBar(view)
      ? reviewBarAction(view, t)
      : undefined;
  const shownAction = inlineDecision ? undefined : (bar ?? action);
  const activeAskId = view.scene.ask?.id;
  const activeKey = view.scene.ask?.requestKey;
  const urgentFacts = view.scene.facts.filter(
    ({ id, value, figure }) =>
      (id.startsWith("wait-") || figure === "off") &&
      (!activeAskId || id !== `wait-${activeAskId}`) &&
      (!activeKey || !value.includes(activeKey)),
  );
  return (
    <section
      className={css.strip}
      aria-label={t("web.tasks.taskPage.taskDecisionsLabel")}
    >
      {view.taskConflictNotice && (
        <WaitingNotice
          heading={t(
            view.requestOutcomeKind === "pending"
              ? "web.tasks.taskPage.stillWaiting"
              : "web.tasks.taskPage.alreadyUpdated",
          )}
        >
          <OutcomeLine
            outcome={{
              kind: view.requestOutcomeKind ?? "refused",
              message: view.taskConflictNotice,
            }}
          />
        </WaitingNotice>
      )}
      {(shownAction || receipt) && (
        <WaitingCard
          action={shownAction}
          receipt={receipt}
          pager={pager}
          animate={view.animateVerdict}
          variant={bar ? "bar" : "card"}
        />
      )}
      {retry}
      <NoReviewerNotice view={view} />
      <DeliveredActs view={view} />
      <AcceptanceAuthorityNotice view={view} />
      {urgentFacts.length > 0 && (
        <Facts
          view={{
            ...view,
            scene: {
              ...view.scene,
              facts: urgentFacts,
            },
          }}
        />
      )}
    </section>
  );
}

export function Side({
  view,
  action,
  receipt,
  pager,
  retry,
}: {
  view: TaskView;
  action?: WaitingAction;
  receipt?: DecisionReceipt;
  pager?: ReactNode;
  retry?: ReactNode;
}) {
  const t = useTranslations();
  const rail = useRef<HTMLDivElement>(null);
  const height = useRef(0);
  useLayoutEffect(() => {
    if (!rail.current) return;
    if (view.decidedNow && height.current) {
      rail.current.style.minBlockSize = `${String(height.current)}px`;
    } else if (!view.verdict) {
      const element = rail.current;
      element.style.minBlockSize = "";
      const measure = () => {
        if (view.mode === "ask" && !view.stale)
          height.current = element.getBoundingClientRect().height;
      };
      measure();
      const observer = new ResizeObserver(measure);
      observer.observe(element);
      return () => {
        observer.disconnect();
      };
    }
  }, [view.verdict, view.decidedNow, view.mode, view.stale, view.tight]);

  if (view.historyRequest) return null;
  const filteredFacts = view.scene.facts.filter(
    ({ id, figure }) =>
      (id.startsWith("wait-") &&
        (!view.scene.ask?.id || id !== `wait-${view.scene.ask.id}`)) ||
      figure === "off",
  );
  const hasContent =
    Boolean(view.taskConflictNotice) ||
    Boolean(action || receipt) ||
    Boolean(retry) ||
    Boolean(view.scene.noReviewerReason) ||
    (!view.stale &&
      view.version === view.latestVersion &&
      isUnrequestedDelivery(view.scene) &&
      view.canRequestReview &&
      view.reviewers.length > 0 &&
      !view.verdict &&
      !view.reviewer) ||
    Boolean(
      view.canDecideResult &&
      !view.canAccept &&
      view.acceptanceAuthority &&
      view.scene.status !== "accepted" &&
      view.verdict !== "accepted",
    ) ||
    filteredFacts.length > 0;
  if (!hasContent) return null;
  return (
    <aside
      className={css.side}
      aria-label={t("web.tasks.taskPage.taskFactsAndDecisionsLabel")}
    >
      {view.taskConflictNotice && (
        <WaitingNotice
          heading={t(
            view.requestOutcomeKind === "pending"
              ? "web.tasks.taskPage.stillWaiting"
              : "web.tasks.taskPage.alreadyUpdated",
          )}
        >
          <OutcomeLine
            outcome={{
              kind: view.requestOutcomeKind ?? "refused",
              message: view.taskConflictNotice,
            }}
          />
        </WaitingNotice>
      )}
      {(action || receipt) && (
        <div className={css.decisionSlot} ref={rail}>
          <WaitingCard
            action={action}
            receipt={receipt}
            pager={pager}
            animate={view.animateVerdict}
          />
        </div>
      )}
      {retry}
      <NoReviewerNotice view={view} />
      <DeliveredActs view={view} />
      <AcceptanceAuthorityNotice view={view} />
      {filteredFacts.length > 0 && (
        <Facts
          view={{
            ...view,
            scene: {
              ...view.scene,
              facts: filteredFacts,
            },
          }}
        />
      )}
    </aside>
  );
}

/** The review bar's content, shared by the phone dock and the side panel's foot. */
export function ReviewDockBody({ view }: { view: TaskView }) {
  const t = useTranslations();
  return (
    <div className={css.reviewDockBody}>
      <p className={css.reviewDockLabel}>
        {t("web.tasks.taskReview.waitingOnYou")}
      </p>
      <div className={css.reviewDockActions}>
        <AsksCount view={view} />
        <ChecksSummary view={view} />
        <Button
          variant="primary"
          size={view.phone ? "touch" : "md"}
          data-review-open=""
          onClick={() => {
            view.openReview();
          }}
        >
          {t("web.tasks.taskReview.reviewAct")}
        </Button>
      </div>
    </div>
  );
}

/** The phone dock while a result's review waits on the reader. */
export function ReviewDock({ view }: { view: TaskView }) {
  const t = useTranslations();
  if (!showsReviewDock(view) || view.layout !== "sheet") return null;
  return (
    <Dock
      id="task-review-dock"
      variant="workspace"
      label={t("web.tasks.taskReview.waitingOnYou")}
      className={css.reviewDock}
    >
      <ReviewDockBody view={view} />
    </Dock>
  );
}

/** Centered desktop question card keeping the prompt and fallback visible, with secondary metadata behind a disclosure. */
export function DesktopQuestionCard({
  view,
  pager,
}: {
  view: TaskView;
  pager?: ReactNode;
}) {
  const t = useTranslations();
  const ask = view.decisionAsk;
  if (!ask || ask.kind !== "answer") return null;
  const { scene } = view;
  const spaceName = scene.spaceName ?? scene.space;
  const subtitle =
    ask.blocking !== false
      ? t("web.tasks.taskPage.phoneSpaceHoldsUp", { space: spaceName })
      : spaceName;
  const hasRequestLink = Boolean(ask.requestKey && ask.requestHref);
  const hasMeta = Boolean(hasRequestLink || ask.from || ask.age);
  const hasDetails = Boolean(
    ask.answerer || ask.note || ask.meanwhile || ask.chatHint || hasMeta,
  );
  const urgentFacts = scene.facts.filter(
    ({ id, value, figure }) =>
      (id.startsWith("wait-") &&
        (!scene.ask?.id || id !== `wait-${scene.ask.id}`) &&
        (!scene.ask?.requestKey || !value.includes(scene.ask.requestKey))) ||
      figure === "off",
  );
  const metaItems = [
    hasRequestLink ? (
      <RequestKeyLink key="request" ask={ask} view={view} />
    ) : null,
    ask.from ? (
      <Link key="from" href={ask.from.href}>
        {ask.from.title}
      </Link>
    ) : null,
    ask.age ? (
      <bdi key="age">{t("web.tasks.taskPage.askedAgo", { age: ask.age })}</bdi>
    ) : null,
  ].filter(Boolean);
  return (
    <div className={css.desktopQuestionSlot}>
      {view.taskConflictNotice && (
        <WaitingNotice
          heading={t(
            view.requestOutcomeKind === "pending"
              ? "web.tasks.taskPage.stillWaiting"
              : "web.tasks.taskPage.alreadyUpdated",
          )}
        >
          <OutcomeLine
            outcome={{
              kind: view.requestOutcomeKind ?? "refused",
              message: view.taskConflictNotice,
            }}
          />
        </WaitingNotice>
      )}
      {urgentFacts.length > 0 && (
        <Facts
          view={{
            ...view,
            scene: {
              ...scene,
              facts: urgentFacts,
            },
          }}
        />
      )}
      <section
        className={css.questionCard}
        aria-label={t("web.tasks.taskPage.phoneAsks", {
          who: ask.name ?? ask.who,
        })}
        data-waiting-card=""
      >
        <div className={css.questionCardHead}>
          <PhoneAskHeader
            name={ask.who}
            bareName={ask.bareName}
            harness={ask.harness}
            title={t("web.tasks.taskPage.phoneAsks", {
              who: ask.name ?? ask.who,
            })}
            subtitle={subtitle}
            markSize="lg"
          />
          {pager}
        </div>
        <h2
          className={css.questionCardTitle}
          tabIndex={-1}
          data-waiting-title=""
        >
          {ask.title}
        </h2>
        {!view.answerRecord && <QuestionFallback ask={ask} />}
        {hasDetails && (
          <Disclosure>
            <DisclosureTrigger
              variant="detail"
              className={css.questionDetailsTrigger}
            >
              {t("web.tasks.taskPage.seeDetails")}
            </DisclosureTrigger>
            <DisclosurePanel>
              <div className={css.questionDetailsBody}>
                {ask.answerer && (
                  <p>
                    {t.rich("web.tasks.taskPage.waitingOnPersonRich", {
                      name: ask.answerer,
                      bdi: (chunks) => <bdi>{chunks}</bdi>,
                    })}
                  </p>
                )}
                {ask.note && <p dir="auto">{ask.note}</p>}
                {ask.meanwhile && (
                  <p dir="auto">
                    {t.rich("web.tasks.taskPage.meanwhileColon", {
                      meanwhile: ask.meanwhile,
                      bdi: (chunks) => <bdi>{chunks}</bdi>,
                    })}
                  </p>
                )}
                {ask.chatHint && <p dir="auto">{ask.chatHint}</p>}
                {metaItems.length > 0 && (
                  <p className={css.questionDetailsMeta}>
                    {metaItems.map((item, index) => (
                      <span key={index}>
                        {index > 0 && <span aria-hidden="true"> · </span>}
                        {item}
                      </span>
                    ))}
                  </p>
                )}
              </div>
            </DisclosurePanel>
          </Disclosure>
        )}
        <TaskQuestionControls view={view} ask={ask} hideFallback />
      </section>
    </div>
  );
}

/** The phone's pinned bar, with the sheet that answers it. */
export function WaitingDock({
  view,
  action,
  receipt,
  pager,
  counted,
}: {
  view: TaskView;
  action?: WaitingAction;
  receipt?: DecisionReceipt;
  pager?: ReactNode;
  /** Whether the bar counts the other requests waiting on the reader. */
  counted?: boolean;
}) {
  const format = useFormats();
  return (
    <Dock
      className={css.phoneDock}
      action={action}
      pager={pager}
      count={
        counted && view.requestPager && view.requestPager.total > 1
          ? format.number(view.requestPager.total)
          : undefined
      }
      receipt={receipt}
      animate={view.animateVerdict}
      focusSheetTitle={Boolean(
        view.decisionAsk &&
        (view.decisionAsk.kind === "answer" ||
          view.decisionAsk.kind === "approval"),
      )}
      open={view.showDecision}
      onOpenChange={view.openDecision}
    />
  );
}

/** Standalone phone decision sheet that mounts independently of the bottom dock bar. */
export function PhoneDecisionSheet({
  view,
  action,
  receipt,
  pager,
  onOpenChange,
}: {
  view: TaskView;
  action?: WaitingAction;
  receipt?: DecisionReceipt;
  pager?: ReactNode;
  onOpenChange: (open: boolean) => void;
}) {
  const t = useTranslations();
  if (!action && !receipt) return null;
  const heading = action?.title ?? receipt?.text ?? view.scene.title;
  const showContext = Boolean(pager || action?.lead);
  const context = showContext ? (
    <span className={css.sheetContext}>
      {action?.lead && (
        <span className={css.sheetContextLead}>{action.lead}</span>
      )}
      {pager}
    </span>
  ) : undefined;
  const showDetail = Boolean(action?.detail);
  const detailNode =
    action?.detail || action?.hint ? (
      <>
        {action.detail}
        {action.hint && <p className={css.actionOrigin}>{action.hint}</p>}
      </>
    ) : undefined;
  return (
    <PhoneSheet open={view.showDecision} onOpenChange={onOpenChange}>
      <PhoneSheetContent
        variant="question"
        size={showDetail ? "tall" : "resting"}
        initialFocus="[data-waiting-title]"
        title={
          <span className={css.titleFocus} tabIndex={-1} data-waiting-title="">
            {heading}
          </span>
        }
        context={context}
        detail={detailNode}
      >
        <div data-drawer-no-drag="">
          {action?.actions ?? null}
          {receipt && !action?.actions && (
            <div className={css.reviewDockBody}>
              <p role="status" data-decision-receipt="">
                {receipt.text}
              </p>
              {receipt.onUndo && (
                <Button variant="ghost" size="touch" onClick={receipt.onUndo}>
                  {t("web.tasks.taskPage.undo")}
                </Button>
              )}
            </div>
          )}
        </div>
      </PhoneSheetContent>
    </PhoneSheet>
  );
}
