"use client";

import { useTranslations } from "#translator";
import type { Translate } from "@lorebay/ui/messages";
import { Button } from "@lorebay/ui/button";
import { Notice } from "@lorebay/ui/notice";
import { QueueRow } from "@lorebay/ui/queue-row";
import { OutcomeLine as WriteLine } from "@lorebay/ui/outcome-line";
import { OutcomeLine, RequestPane } from "@lorebay/ui/request-pane";
import { RequestChip } from "@lorebay/ui/request-chip";
import { useContext, useState, type ReactNode, type RefObject } from "react";
import { FrameSingleKeys } from "../../../../shell/app-frame";
import {
  RequestManagementForm,
  RequestManagementMenu,
  type ManagementMode,
} from "../../../spaces/requests/hand-off/hand-off-view";
import {
  needsStepUp,
  type DecisionDetails,
  type Receipt,
  type Request,
} from "../../../spaces/requests/request";
import { RequestByline } from "../../../spaces/requests/request-byline";
import {
  RequestDetail,
  RequestReference,
} from "../../../spaces/requests/waiting-on-you/request-detail";
import type { DeclineReasons } from "../../../spaces/requests/waiting-on-you/review-evidence";
import { ActivityDetail } from "./all";
import { isOpenRequest, type Activity } from "./activity";
import { FailedWrites } from "./failed-writes";
import {
  isTakenBack,
  requestWords,
  taskVerdict,
  verbLabel,
  verbSelectKey,
  type InboxDecisionBinding,
  type InboxViewProps,
} from "./inbox-model";
import { requestActor } from "../../../spaces/requests/request-actor";
import { relayProvenance } from "../../../../relay-provenance";
import css from "./inbox-view.module.css";

function bindingKey({ operation, targetId, version }: InboxDecisionBinding) {
  return [operation, targetId ?? "", typeof version, String(version)]
    .map((value) => `${String(value.length)}:${value}`)
    .join("");
}

export function receiptOf(
  t: Translate,
  item: Activity,
  view: InboxViewProps,
  takeBack?: () => void,
  undoTakeBack?: () => void,
): Receipt | undefined {
  const { receipt, minutes, id } = item;
  if (!receipt || view.heldPicks[id]) return undefined;
  const when = view.readTime(minutes).label;
  if (isTakenBack(view.takenBack, id))
    return {
      words: t("web.catchUp.inbox.takenBack"),
      when,
      action: undoTakeBack && {
        label: t("web.catchUp.inbox.undo"),
        run: undoTakeBack,
      },
    };
  const outcome = view.outcomes[id];
  const actor =
    outcome?.actor ??
    (item.actorIsYou ? t("web.catchUp.inbox.you") : item.actor);
  const channel =
    receipt.channelCode === "web"
      ? t("web.catchUp.inbox.onTheWebTitle")
      : receipt.channel;
  const act = (chunks: ReactNode) => <bdi>{chunks}</bdi>;
  const txt = (chunks: ReactNode) => <bdi>{chunks}</bdi>;
  const verdict = taskVerdict(t, {
    actor,
    text: receipt.text,
    verb: receipt.verb,
    version: item.request?.submittedVersion,
  });
  return {
    words:
      receipt.closingDecision ??
      outcome?.rich ??
      (verdict &&
        [verdict.decision, verdict.reason].filter(Boolean).join(" · ")) ??
      outcome?.message ??
      (actor
        ? receipt.text
          ? t.rich("web.catchUp.inbox.receiptByActor", {
              actor,
              verb: verbSelectKey(receipt.verb),
              text: receipt.text,
              act,
              txt,
            })
          : t.rich("web.catchUp.inbox.receiptByActorNoText", {
              actor,
              verb: verbSelectKey(receipt.verb),
              act,
            })
        : receipt.text
          ? t("web.catchUp.inbox.receiptNoActor", {
              verb: verbLabel(t, receipt.verb),
              text: receipt.text,
            })
          : verbLabel(t, receipt.verb)),
    detail: [
      relayProvenance(channel, receipt.attribution),
      item.after,
      receipt.reply &&
        t("web.catchUp.inbox.said", {
          name: `\u2068${receipt.replyBy ?? item.actor ?? ""}\u2069`,
          reply: `\u2068${receipt.reply}\u2069`,
        }),
    ]
      .filter(Boolean)
      .join(" · "),
    when,
    trail: view.receiptTrails?.[id],
    action: takeBack && { label: t("web.catchUp.inbox.notMe"), run: takeBack },
  };
}

export function InboxRecord({
  view,
  request,
  activity,
  foldChild,
  onFoldChildChange,
  answerScope,
  focusPane,
  written,
  onWrite,
  declineReasons,
  answerSent,
  viewed,
  onView,
  undo,
  takeBack,
  readChange,
  writeManagement,
  busy,
  next,
  decide,
  showEffects,
  cardPosition,
  inSplit = false,
  onNextWaiting,
  hasNextWaiting,
  nextWaitingTitle,
  phoneMoreTarget,
}: {
  view: InboxViewProps;
  request?: Request;
  activity?: Activity;
  foldChild?: Request;
  onFoldChildChange: (id?: string) => void;
  answerScope: RefObject<HTMLElement | null>;
  focusPane: () => void;
  written: Readonly<Record<string, { text: string } | undefined>>;
  onWrite: (id: string, text: string) => void;
  declineReasons: (request: Request) => DeclineReasons;
  answerSent?: boolean;
  viewed: Readonly<Record<string, readonly string[]>>;
  onView: (id: string, changes: readonly string[]) => void;
  undo: (request: Request) => (() => void) | undefined;
  takeBack: (activity: Activity, undoing?: boolean) => (() => void) | undefined;
  readChange: (activity: Activity, read: boolean) => void;
  busy: ReadonlySet<string>;
  writeManagement: (
    request: Request,
    intent: "transfer" | "later",
    choice: string,
    reason?: string,
    done?: () => void,
  ) => void;
  next: (id: string) => void;
  showEffects: () => void;
  decide: (
    request: Request,
    binding: InboxDecisionBinding,
    answer: string,
    pointer?: boolean,
    details?: DecisionDetails,
  ) => Promise<boolean>;
  cardPosition?: {
    index: number;
    total: number;
    onPrevious?: () => void;
    onNext?: () => void;
  };
  inSplit?: boolean;
  onNextWaiting?: () => void;
  hasNextWaiting?: boolean;
  nextWaitingTitle?: string;
  phoneMoreTarget?: HTMLElement | null;
}) {
  const t = useTranslations();
  const singleKeys = useContext(FrameSingleKeys);
  const [mode, setMode] = useState<ManagementMode>(
    view.initiallyManage ?? "menu",
  );
  const [lastEditor, setLastEditor] = useState<{
    read: object;
    callbacks: NonNullable<InboxViewProps["decisions"]>[string];
    management: NonNullable<InboxViewProps["management"]>[string];
    days: InboxViewProps["answerDays"];
    review: Request["review"];
  }>();
  const { phone, actors, org, spaces, readTime } = view;
  const detailId = request?.id ?? activity?.id;
  const locked = Boolean(
    view.lostReplies?.has(foldChild?.id ?? detailId ?? ""),
  );
  const current = foldChild ?? request;
  const navigation =
    view.detailNavigation && view.detailNavigation.id === detailId
      ? {
          ...view.detailNavigation.value,
          onNavigate: view.navigation.onNavigate,
        }
      : view.navigation;
  const writeRetries = view.writeRetries?.filter(
    ({ id }) => id === (current?.id ?? activity?.id),
  );
  const retry = view.focusRetry?.id === detailId ? view.focusRetry : undefined;
  const focusRetry = retry && (
    <>
      {retry.detail && (
        <Notice tone="danger" role="alert">
          {retry.detail}
        </Notice>
      )}
      <Button size="sm" onClick={retry.run}>
        {t("web.catchUp.inbox.tryAgain")}
      </Button>
    </>
  );
  const readAction =
    phone &&
    view.tab === "all" &&
    activity?.updateId &&
    !isOpenRequest(activity)
      ? {
          unread: view.unread.has(activity.id),
          disabled: busy.has(`read:${activity.updateId}`),
          toggle: () => {
            readChange(activity, view.unread.has(activity.id));
          },
        }
      : undefined;

  function openFoldChild(id?: string) {
    onFoldChildChange(id);
    setMode("menu");
  }

  const takeBackAction = !locked && activity ? takeBack(activity) : undefined;
  const receipt =
    activity &&
    receiptOf(
      t,
      activity,
      view,
      takeBackAction &&
        (activity.receipt?.effect ? showEffects : takeBackAction),
      locked ? undefined : takeBack(activity, true),
    );

  const error = detailId && view.errors?.[detailId];
  const outcome = current ? view.outcomes[current.id] : undefined;
  const note = view.heldNotes?.[foldChild?.id ?? detailId ?? ""];
  const heldNote = note?.kind === "accepted" && outcome ? undefined : note;
  if (!current)
    return (
      activity && (
        <ActivityDetail
          item={activity}
          phone={phone}
          actors={actors}
          org={org}
          spaces={spaces}
          readTime={readTime}
          readAction={readAction}
          navigation={navigation}
          receipt={
            (retry ||
              receipt ||
              error ||
              heldNote ||
              Boolean(writeRetries?.length)) && (
              <>
                {error && (
                  <Notice tone="danger" role="alert">
                    {error}
                  </Notice>
                )}
                <WriteLine outcome={heldNote} />
                {focusRetry}
                <FailedWrites
                  retries={writeRetries}
                  phoneRecord={phone}
                  returnFocus={focusPane}
                />
                {receipt && (
                  <OutcomeLine
                    words={receipt.words}
                    detail={receipt.detail}
                    action={receipt.action}
                  />
                )}
              </>
            )
          }
        />
      )
    );

  const { id } = current;
  const targetSpace = spaces[current.target.spaceId];
  const space = targetSpace && {
    href: targetSpace.href,
    label: targetSpace.name,
  };
  const held = view.heldPicks[id];
  const undoHold = undo(current);
  const callbacks = view.decisions?.[id];
  const editor = view.editor?.id === id ? view.editor : undefined;
  const policy = view.management?.[id];
  if (editor?.ready && lastEditor?.read !== editor.ready)
    setLastEditor({
      read: editor.ready,
      callbacks,
      management: policy,
      days: view.answerDays,
      review: current.review,
    });
  const suspended = editor !== undefined && !editor.ready;
  const editorCallbacks = suspended ? lastEditor?.callbacks : callbacks;
  const editorPolicy = suspended ? lastEditor?.management : policy;
  const allowed =
    !(view.canDecide && !view.canDecide(current)) &&
    !view.unavailable?.[id] &&
    !busy.has(`decision:${id}`);
  const stepUp = needsStepUp(current);
  const inlineAllowed = (verb: string) =>
    allowed &&
    !!callbacks?.inline?.[verb] &&
    (!view.offline || verb === "Answered");
  const editorAllowed = (verb: string) =>
    suspended ? Boolean(editorCallbacks?.inline?.[verb]) : inlineAllowed(verb);
  const changesDecisions = allowed &&
    !stepUp &&
    !view.offline &&
    callbacks && {
      approve: (change: string) => {
        const binding = callbacks.changes?.[change]?.approve;
        return (
          binding &&
          (() => {
            void decide(current, binding, "");
          })
        );
      },
      decline: (change: string) => {
        const binding = callbacks.changes?.[change]?.decline;
        return (
          binding &&
          ((reason: string) => {
            void decide(current, binding, "", false, { reason });
          })
        );
      },
      approveRemaining:
        callbacks.approveRemaining &&
        (() => {
          const binding = callbacks.approveRemaining;
          if (binding) void decide(current, binding, "");
        }),
    };
  const notice =
    view.remoteOutcome === id
      ? {
          words:
            outcome?.rich ??
            outcome?.message ??
            t("web.catchUp.inbox.answeredElsewhere"),
          detail: outcome?.answer,
          when: current.age,
          action: {
            label: t("web.catchUp.inbox.nextRequest"),
            run: () => {
              next(id);
            },
          },
        }
      : view.offline && held && outcome
        ? {
            words: t("web.catchUp.inbox.outcomeSpaced", {
              verb: verbLabel(t, outcome.verb),
              answer: outcome.answer,
            }),
            detail: t("web.catchUp.inbox.offlineHeldDetail"),
            when: current.age,
            action: undoHold && {
              label: t("web.catchUp.inbox.undo"),
              run: undoHold,
            },
          }
        : receipt || outcome
          ? undefined
          : (view.unavailable?.[id] ??
            (view.canDecide && !view.canDecide(current)
              ? {
                  words: t("web.catchUp.inbox.readOnly"),
                  when: current.age,
                }
              : view.offline && current.kind !== "Question"
                ? {
                    words: t("web.catchUp.inbox.reconnectToDecide"),
                    when: current.age,
                  }
                : undefined));

  if (current.fold)
    return (
      <RequestPane>
        <RequestChip kind={current.kind} blocking={current.blocking} />
        <RequestReference
          space={space}
          request={current}
          navigation={navigation}
        />
        <h2 tabIndex={-1} data-pane-heading className={css.foldTitle}>
          {current.question}
        </h2>
        <div className={css.foldList}>
          {current.fold.map((child) => {
            const outcome = view.outcomes[child.id];
            const error = view.errors?.[child.id];
            const phoneLine =
              (phone && error && view.shortErrors?.[child.id]) || error;
            return (
              <QueueRow
                key={child.id}
                id={child.id}
                kind={child.kind}
                actor={requestActor(child, actors)}
                phone={phone}
                when={child.age}
                words={requestWords(t, child, undefined, phone)}
                detail={
                  phoneLine ??
                  (outcome ? (
                    t("web.catchUp.inbox.outcomeSpaced", {
                      verb: verbLabel(t, outcome.verb),
                      answer: outcome.answer,
                    })
                  ) : (
                    <RequestByline request={child} wrap={phone} />
                  ))
                }
                detailError={!!error}
                detailSuffix={outcome || error ? undefined : child.note}
                pressed={false}
                choose={() => {
                  openFoldChild(child.id);
                }}
                onUndo={
                  phone || view.lostReplies?.has(child.id)
                    ? undefined
                    : undo(child)
                }
              />
            );
          })}
        </div>
      </RequestPane>
    );

  const managed =
    !locked &&
    ((editorPolicy?.transfer && view.onTransfer) ||
      (editorPolicy?.canAcknowledge && view.onAnswerLater)) &&
    !view.alsoDecide?.some((request) => request.id === id) &&
    !receipt &&
    !outcome &&
    !view.offline &&
    !view.unavailable?.[id] &&
    (!notice || editorPolicy.transfer?.intent === "reassign");
  const transferKey =
    editorCallbacks?.inline?.Reassigned ??
    editorCallbacks?.inline?.["Handed off"];
  const managementBinding =
    mode === "answer-later"
      ? editorCallbacks?.inline?.Acknowledged
      : transferKey;
  const management = {
    request: current,
    phone,
    transfer: view.onTransfer ? editorPolicy?.transfer : undefined,
    days:
      editorPolicy?.canAcknowledge && view.onAnswerLater
        ? ((suspended ? lastEditor?.days : view.answerDays) ?? [])
        : [],
    suspended,
    openInitially: view.initiallyMenu,
    mode,
    onMode: setMode,
    onTransfer: (person: string, reason: string) => {
      const transfer = policy?.transfer;
      if (suspended || !transfer) return;
      writeManagement(current, "transfer", person, reason, () => {
        if (transfer.intent === "reassign") return;
        if (foldChild) openFoldChild();
        else next(id);
      });
    },
    onLater: (day: string) => {
      if (suspended || !policy?.canAcknowledge) return;
      writeManagement(current, "later", day);
    },
  };
  const form = managed &&
    (mode === "hand-off"
      ? editorPolicy.transfer
      : mode === "answer-later" && editorPolicy.canAcknowledge) && (
      <RequestManagementForm
        key={managementBinding && bindingKey(managementBinding)}
        {...management}
      />
    );
  const reassigning =
    mode === "hand-off" && editorPolicy?.transfer?.intent === "reassign";
  const editorKeys = Object.fromEntries(
    Object.entries(editorCallbacks?.inline ?? {}).flatMap(([verb, binding]) =>
      binding ? [[verb, bindingKey(binding)]] : [],
    ),
  );
  const knowledgeDraft =
    suspended && lastEditor?.review?.kind === "knowledge"
      ? lastEditor.review
      : undefined;
  const detailRequest = knowledgeDraft
    ? { ...current, review: knowledgeDraft }
    : current;
  const refusal = view.errors?.[id];
  const knowledgeRefusal =
    detailRequest.changes && !detailRequest.review && !detailRequest.reviewError
      ? refusal
      : undefined;
  const dismissBinding =
    current.kind === "Question" && inlineAllowed("Dismissed")
      ? callbacks?.inline?.Dismissed
      : undefined;
  const actionsLocked = Boolean(
    suspended || locked || writeRetries?.some((retry) => retry.sending),
  );
  const closed = view.closed?.id === id ? view.closed : undefined;
  function dismissQuestion() {
    if (actionsLocked || !dismissBinding || !current) return;
    void decide(current, dismissBinding, current.question);
  }
  return (
    <>
      <RequestDetail
        key={id}
        closed={closed}
        answerMayHaveArrived={view.lostReplies?.has(id)}
        request={detailRequest}
        shortcuts={singleKeys}
        cardPosition={cardPosition}
        onNextWaiting={onNextWaiting}
        hasNextWaiting={hasNextWaiting}
        nextWaitingTitle={nextWaitingTitle}
        phoneMoreTarget={phoneMoreTarget}
        inSplit={inSplit}
        answerScope={answerScope}
        actor={requestActor(current, actors)}
        space={space}
        provenance={view.provenance[id] ?? []}
        outcome={outcome}
        receipt={receipt}
        notice={notice}
        readOnlyHint={
          view.joinWaitsOn?.id === id
            ? t.rich("web.catchUp.inbox.waitingOnName", {
                name: view.joinWaitsOn.name,
                v: (chunks) => <bdi>{chunks}</bdi>,
              })
            : undefined
        }
        details={view.inboxPaneDetails?.[id]}
        back={
          foldChild && (
            <Button
              size="sm"
              variant="ghost"
              onClick={() => {
                openFoldChild();
              }}
            >
              {t("web.catchUp.inbox.backToGrouped")}
            </Button>
          )
        }
        management={
          !actionsLocked &&
          (managed || dismissBinding) && (
            <RequestManagementMenu
              {...management}
              onDismiss={dismissBinding ? dismissQuestion : undefined}
              dismissLabel={t("web.catchUp.inbox.dismissQuestion")}
            />
          )
        }
        actionOverride={reassigning ? undefined : form || undefined}
        error={knowledgeRefusal ? undefined : refusal}
        phone={phone}
        offline={view.offline}
        proposalNotMe={actionsLocked ? undefined : view.proposalNotMe}
        recovery={
          (heldNote || knowledgeRefusal || Boolean(writeRetries?.length)) && (
            <>
              <WriteLine outcome={heldNote} />
              {knowledgeRefusal && (
                <Notice tone="danger" role="alert">
                  {knowledgeRefusal}
                </Notice>
              )}
              <FailedWrites
                retries={writeRetries}
                phoneRecord={phone}
                returnFocus={focusPane}
              />
            </>
          )
        }
        afterActions={
          (focusRetry ||
            readAction ||
            view.history?.[id]?.some((entry) => entry.receipt)) && (
            <>
              {focusRetry}
              {view.history?.[id]?.map((entry, index) => {
                const facts = entry.receipt;
                if (!facts) return null;
                const reverse = actionsLocked ? undefined : takeBack(entry);
                return (
                  <OutcomeLine
                    key={entry.receiptKey ?? `${entry.id}:${String(index)}`}
                    words={[entry.actor, verbLabel(t, facts.verb), facts.text]
                      .filter(Boolean)
                      .join(" · ")}
                    detail={[
                      relayProvenance(
                        facts.channelCode === "web"
                          ? t("web.catchUp.inbox.onTheWebTitle")
                          : facts.channel,
                        facts.attribution,
                      ),
                      entry.after,
                      facts.reply &&
                        t("web.catchUp.inbox.said", {
                          name: `\u2068${facts.replyBy ?? entry.actor ?? ""}\u2069`,
                          reply: `\u2068${facts.reply}\u2069`,
                        }),
                      readTime(entry.minutes).label,
                    ]
                      .filter(Boolean)
                      .join(" · ")}
                    action={
                      reverse && {
                        label: t("web.catchUp.inbox.notMe"),
                        run: reverse,
                      }
                    }
                  />
                );
              })}
              {readAction && (
                <Button
                  variant="ghost"
                  disabled={readAction.disabled}
                  onClick={readAction.toggle}
                >
                  {readAction.unread
                    ? t("web.catchUp.inbox.markAsRead")
                    : t("web.catchUp.inbox.markAsUnread")}
                </Button>
              )}
            </>
          )
        }
        settled={view.settledChanges[id] ?? {}}
        navigation={navigation}
        isDecisionAllowed={editorAllowed}
        editorKeys={editorKeys}
        actionsSuspended={actionsLocked}
        changesDecisions={changesDecisions || undefined}
        knowledgeReview={
          (allowed || Boolean(knowledgeDraft)) &&
          !view.offline &&
          editorCallbacks &&
          detailRequest.review?.kind === "knowledge"
            ? {
                approve: (id) => {
                  const binding = editorCallbacks.changes?.[id]?.approve;
                  return (
                    binding &&
                    (() => {
                      if (!actionsLocked) void decide(current, binding, "");
                    })
                  );
                },
                takeBack: (id) => {
                  const change =
                    detailRequest.review?.kind === "knowledge"
                      ? detailRequest.review.proposals.find((p) => p.id === id)
                      : undefined;
                  const takeBack = view.onWithdrawChange;
                  return change?.mayTakeBack && takeBack
                    ? () => takeBack(change)
                    : undefined;
                },
                canBatchDecline: (id) =>
                  editorCallbacks.changes?.[id]?.decline?.operation ===
                  "decline_knowledge",
                decline: (id) => {
                  const binding = editorCallbacks.changes?.[id]?.decline;
                  return (
                    binding &&
                    ((reason, details) => {
                      if (actionsLocked) return Promise.resolve(false);
                      return decide(current, binding, "", false, {
                        ...details,
                        reason,
                      });
                    })
                  );
                },
              }
            : undefined
        }
        approveLabel={callbacks?.inline?.Approved?.label}
        approveAccessibleName={callbacks?.inline?.Approved?.accessibleName}
        approveBlocked={callbacks?.approveBlocked}
        held={held}
        initialDecisionForm={view.initialDecisionForm}
        initialKnowledgeDecline={view.initialKnowledgeDecline}
        initialWriteAnswer={view.initialWriteAnswer}
        written={written[id]?.text}
        declineReasons={declineReasons(current)}
        answerSent={answerSent}
        sending={busy.has(`decision:${id}`)}
        onWrite={(text) => {
          onWrite(id, text);
        }}
        onDecision={(verb, answer, pointer, details) => {
          const binding = callbacks?.inline?.[verb];
          if (binding && inlineAllowed(verb))
            void decide(current, binding, answer, pointer, details);
        }}
        viewed={viewed[id] ?? []}
        onView={(changes) => {
          onView(id, changes);
        }}
        onUndo={undoHold}
      />
      {reassigning && form}
    </>
  );
}
