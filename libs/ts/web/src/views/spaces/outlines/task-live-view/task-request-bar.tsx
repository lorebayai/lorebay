"use client";

import { useTranslations } from "#translator";
import { WaitingRequestBar, type RoadActor } from "@lorebay/ui/goal-live-road";
import { useState } from "react";
import {
  isolateText,
  verdictPermissions,
  type TaskLiveQuestion,
  type TaskLiveViewProps,
} from "./model";
import type { OpenTaskRecord } from "./task-now";

function barActionKey(kind: TaskLiveQuestion["kind"], viewOnly: boolean) {
  if (kind === "approval") {
    return viewOnly
      ? "web.outlines.bar.viewApproval"
      : "web.outlines.bar.openApproval";
  }
  if (kind === "question") {
    return viewOnly
      ? "web.outlines.bar.viewQuestion"
      : "web.outlines.bar.openQuestion";
  }
  return viewOnly
    ? "web.outlines.bar.viewRequest"
    : "web.outlines.bar.openRequest";
}

export function TaskRequestBar({
  scene,
  address,
  answers,
  canAnswer,
  onUndo,
  phone,
  outlined,
  open,
  actor,
  readerId,
}: Pick<
  TaskLiveViewProps,
  | "scene"
  | "address"
  | "answers"
  | "canAnswer"
  | "onUndo"
  | "phone"
  | "readerId"
> & {
  actor: (name: string) => RoadActor;
  outlined: boolean;
  open: OpenTaskRecord;
}) {
  const t = useTranslations();
  const [offset, setOffset] = useState(0);
  const available = scene.requests.filter(
    ({ id }) => answers[id]?.status !== "recorded",
  );
  const own = available.filter(
    ({ id }) =>
      canAnswer(id) &&
      !(address.selection?.kind === "request" && address.selection.id === id),
  );
  const verdict = verdictPermissions(scene, address);
  const review =
    !scene.verdict &&
    (verdict.accept || verdict.change || verdict.stale) &&
    address.selection?.kind !== "result"
      ? scene.review
      : undefined;
  const entries = [
    ...own.map((question) => ({ kind: "question", question }) as const),
    ...(review ? [{ kind: "result", review } as const] : []),
  ];
  const total = entries.length;
  const position = offset % Math.max(1, total);
  const other =
    total === 0 && !address.selection
      ? available.find(({ id }) => !canAnswer(id))
      : undefined;
  const entry = entries[position];
  const question = entry?.kind === "question" ? entry.question : undefined;
  const selectedQuestion = other ?? question;
  const mine = other?.answererId
    ? other.answererId === readerId
    : other?.answerer === scene.viewer;
  // The reader's own review is theirs to do, though not from this page.
  const theirs = mine && other?.reviewHref ? undefined : other;
  const result = entry?.kind === "result" ? entry.review : undefined;
  if (!entry && !other) return null;
  const held =
    question && answers[question.id]?.status === "held"
      ? answers[question.id]
      : undefined;
  const title =
    theirs?.answerer ??
    (held
      ? t("web.outlines.task.answered", { text: isolateText(held.text) })
      : (result?.title ?? selectedQuestion?.short));
  return (
    <WaitingRequestBar
      actor={actor(theirs?.answerer ?? selectedQuestion?.asker ?? scene.agent)}
      title={title ?? ""}
      amount={question?.amount}
      action={t(
        theirs && !theirs.reviewHref
          ? barActionKey(theirs.kind, true)
          : held
            ? "web.outlines.task.undo"
            : result
              ? "web.outlines.bar.review"
              : selectedQuestion?.reviewHref
                ? "web.outlines.bar.reviewOnTask"
                : barActionKey(selectedQuestion?.kind, false),
      )}
      position={position + 1}
      total={total}
      phone={phone}
      layout={outlined ? "outline" : "canvas"}
      neutral={Boolean(address.selection)}
      taskRequest={
        theirs
          ? {
              state: "other",
              detail: t(
                mine
                  ? "web.outlines.task.answeringOnHold"
                  : theirs.reviewHref
                    ? "web.outlines.bar.reviewsOnTask"
                    : theirs.chat
                      ? "web.outlines.bar.answersHereOrChat"
                      : "web.outlines.bar.answersHere",
              ),
            }
          : held
            ? { state: "held" }
            : { state: "waiting", detail: t("web.outlines.task.waitingOnYou") }
      }
      onPrevious={() => {
        setOffset((position + total - 1) % Math.max(1, total));
      }}
      onNext={() => {
        setOffset((position + 1) % Math.max(1, total));
      }}
      onOpen={() => {
        if (held?.optionId)
          onUndo({ subject: held.subject, optionId: held.optionId });
        else if (result) open({ kind: "result" });
        else if (selectedQuestion)
          open({ kind: "request", id: selectedQuestion.id });
      }}
    />
  );
}
