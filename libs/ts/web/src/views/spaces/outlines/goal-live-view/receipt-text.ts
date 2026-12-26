import type { Formats } from "@lorebay/ui/format";
import type { Translate } from "@lorebay/ui/messages";
import { isolateText } from "../task-live-view/model";
import {
  changeTags,
  declineResult,
} from "../../requests/waiting-on-you/decision-reason";
import type { InboxOperation } from "../../../../api/requests";
import type { Request } from "../../requests/request";
import type { Answer } from "./view-model";

const operations: Partial<Record<InboxOperation, string>> = {
  approve_request: "approved",
  decline_request: "declined",
  answer_request: "answered",
  accept_task: "accepted",
  return_task: "returned",
  decline_task: "declined",
  approve_goal: "approved",
  confirm_goal: "confirmed",
  not_yet_goal: "notYet",
  accept_goal: "accepted",
  decline_goal: "declined",
  answer_goal: "provided",
};

const codes: Readonly<Record<string, string>> = {
  Approved: "approved",
  Accepted: "accepted",
  "Changes requested": "returned",
  Declined: "declined",
  Answered: "answered",
  Provided: "provided",
  Confirmed: "confirmed",
  "Not yet": "notYet",
};

export function paymentDetails(request: Request) {
  const { amount, payee } = request;
  return amount || payee ? { amount, payee } : undefined;
}

export function paymentValues(payment: NonNullable<Answer["payment"]>) {
  return {
    detail: payment.amount ? (payment.payee ? "both" : "amount") : "payee",
    amount: isolateText(payment.amount ?? ""),
    payee: isolateText(payment.payee ?? ""),
  };
}

function receiptValue(t: Translate, answer: Answer) {
  const choice = answer.details?.reasonChoice;
  const text = answer.details?.reasonText;
  if (answer.operation === "decline_task") {
    if (choice === "duplicate" && text)
      return t("web.goalOutlines.request.duplicateReason", {
        task: isolateText(text),
      });
    const id =
      choice === "not_needed"
        ? "unneeded"
        : choice === "wrong_approach"
          ? "approach"
          : undefined;
    const label = declineResult(t).find((option) => option.id === id)?.label;
    if (label)
      return text
        ? t("web.goalOutlines.request.taggedReason", {
            tag: label,
            text: isolateText(text),
          })
        : label;
  } else if (answer.operation === "return_task" && text) {
    const tag = changeTags(t).find((option) => option.id === choice)?.label;
    return tag
      ? t("web.goalOutlines.request.taggedReason", {
          tag,
          text: isolateText(text),
        })
      : isolateText(text);
  }
  return isolateText(answer.reason ?? answer.answer);
}

export function receiptText(t: Translate, formats: Formats, answer: Answer) {
  if (answer.alreadyAnswered)
    return t("web.goalOutlines.request.alreadyAnswered", {
      actor: isolateText(answer.actor),
      time: receiptTime(formats, answer),
    });
  const code =
    (answer.operation && operations[answer.operation]) ??
    codes[answer.verb] ??
    "other";
  if (code === "approved" && answer.payment)
    return t(
      "web.goalOutlines.request.approvedPayment",
      paymentValues(answer.payment),
    );
  const value = receiptValue(t, answer);
  return t("web.goalOutlines.request.receiptText", {
    code,
    fallback: isolateText(answer.verb),
    hasValue: value ? "yes" : "no",
    value,
  });
}

export function receiptChannel(t: Translate, answer: Answer) {
  return t(
    answer.channel === "chat"
      ? "web.goalOutlines.request.receiptChat"
      : "web.goalOutlines.request.receiptWeb",
  );
}

export function receiptTime(formats: Formats, answer: Answer) {
  return answer.at === undefined ? "" : formats.time(answer.at);
}
