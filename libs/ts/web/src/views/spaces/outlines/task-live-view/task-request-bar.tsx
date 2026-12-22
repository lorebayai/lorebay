"use client";

import { WaitingRequestBar, type RoadActor } from "@lorebay/ui/goal-live-road";
import { useState } from "react";
import { verdictPermissions, type TaskLiveViewProps } from "./model";
import type { OpenTaskRecord } from "./task-now";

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
  const result = entry?.kind === "result" ? entry.review : undefined;
  if (!entry && !other) return null;
  const held =
    question && answers[question.id]?.status === "held"
      ? answers[question.id]
      : undefined;
  const title =
    other?.answerer ??
    (held ? `Answered ${held.text}` : (result?.title ?? question?.short));
  return (
    <WaitingRequestBar
      actor={actor(other?.answerer ?? question?.asker ?? scene.agent)}
      title={title ?? ""}
      amount={question?.amount}
      action={
        other
          ? "View question"
          : held
            ? "Undo"
            : result
              ? "Review"
              : "Open question"
      }
      position={position + 1}
      total={total}
      phone={phone}
      layout={outlined ? "outline" : "canvas"}
      neutral={Boolean(address.selection)}
      taskRequest={
        other
          ? {
              state: "other",
              detail: (
                other.answererId
                  ? other.answererId === readerId
                  : other.answerer === scene.viewer
              )
                ? "Answering is on hold"
                : `answers here${other.chat ? " or in their own chat" : ""}`,
            }
          : held
            ? { state: "held" }
            : { state: "waiting", detail: "Waiting on you" }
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
