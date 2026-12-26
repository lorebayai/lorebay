"use client";

import { useTranslations } from "#translator";
import { Button, type ButtonProps } from "@lorebay/ui/button";
import { CheckPip, CheckPipsTrack } from "@lorebay/ui/check-pips";
import { DialogFooter } from "@lorebay/ui/dialog";
import { Link } from "@lorebay/ui/link";
import { isolateValues, LtrValue, DotValues } from "@lorebay/ui/ltr-value";
import { Textarea } from "@lorebay/ui/textarea";
import { useContext, useId, useRef, useState, type ReactNode } from "react";
import { isReleased } from "../../../../capabilities";
import { FrameWebBase } from "../../../../shell/app-frame";
import {
  allowedRouteHref,
  followRouteLink,
  type RouteNavigation,
} from "../../../../shell/route-navigation";
import {
  needsStepUp,
  requestHref,
  shownTarget,
  type Decide,
  type Request,
} from "../request";
import { requestTargetHref } from "../request-target";
import {
  ActionRow,
  type DialogPlacement,
  type SplitDecisionLayout,
} from "./action-row";
import { ReasonForm, type DecisionReason } from "./decision-reason";
import { ResultCard } from "./result-card";
import { TermWords } from "./review-evidence";
import { ResultVerdictActions, type ResultVerdict } from "./result-verdict";
import css from "./decision-view.module.css";

export function PaymentEvidence({
  amount,
  payee,
  period,
  gate,
  target,
  focused,
  navigation,
}: {
  amount: string;
  payee?: string;
  period?: string;
  gate?: string;
  target?: Request["target"];
  focused?: boolean;
  navigation?: RouteNavigation;
}) {
  const base = useContext(FrameWebBase);
  const href =
    navigation && target && requestTargetHref(base, navigation, target);
  return (
    <div className={css.approval} data-focused={focused || undefined}>
      <div className={css.approvalTerms}>
        <strong>
          <LtrValue>{amount}</LtrValue>
        </strong>
        <span dir="auto">{[payee, period].filter(Boolean).join(" · ")}</span>
      </div>
      {gate && (
        <p className={css.evidence} dir="auto">
          {focused ? (
            <>
              {target?.objectKey && (
                <>
                  {href ? (
                    <Link
                      href={href}
                      onClick={(event) => {
                        followRouteLink(event, href, navigation.onNavigate);
                      }}
                    >
                      {target.objectKey}
                    </Link>
                  ) : (
                    target.objectKey
                  )}{" "}
                  ·{" "}
                </>
              )}
              <strong>Ask before:</strong>{" "}
              <q dir="auto">{isolateValues(gate)}</q>
            </>
          ) : (
            isolateValues(gate)
          )}
        </p>
      )}
    </div>
  );
}

export function DecisionEvidence({
  request,
  navigation,
}: {
  request: Request;
  navigation: RouteNavigation;
}) {
  const base = useContext(FrameWebBase);
  const { amount, result, target, askBefore, goalFact } = request;
  if (request.achievementChecks?.length)
    return (
      <ul className={css.checks} data-single aria-label="Checks">
        {request.achievementChecks.map(({ key, wording, evidence, source }) => (
          <li key={key}>
            <div className={css.checkWords}>
              <span>
                {key} · <TermWords value={wording} />
              </span>
              <span dir="auto">{source}</span>
              {evidence.length > 0 && (
                <ul aria-label="Evidence">
                  {evidence.map((line, index) => (
                    <li key={index} dir="auto">
                      {line}
                    </li>
                  ))}
                </ul>
              )}
            </div>
          </li>
        ))}
      </ul>
    );
  if (amount)
    return (
      <PaymentEvidence
        amount={amount}
        payee={request.payee}
        period={request.approvalPeriod}
        gate={askBefore}
      />
    );
  if (goalFact)
    return (
      <div className={css.approval}>
        <div className={css.approvalTerms}>
          <strong>
            {goalFact.passed === goalFact.total
              ? `All ${String(goalFact.total)} checks pass`
              : `${String(goalFact.passed)} of ${String(goalFact.total)} checks pass`}
          </strong>
          {!request.achievement && (
            <CheckPipsTrack
              states={Array.from({ length: goalFact.total }, (_, index) =>
                index < goalFact.passed ? "passed" : "unchecked",
              )}
            />
          )}
          <span>
            <DotValues
              values={[target.title, goalFact.owner, `Due ${goalFact.due}`]}
            />
          </span>
        </div>
        {request.achievement && (
          <>
            <ul className={css.checks} aria-label="Checks">
              {request.achievement.checks.map((check) => {
                const href = allowedRouteHref(
                  base,
                  navigation,
                  check.href,
                  ["task", "goal", "knowledge", "file", "goal_check_file"],
                  { spaceId: check.spaceId ?? target.spaceId },
                );
                return (
                  <li key={check.key}>
                    <CheckPip state="passed" size="md" aria-hidden="true" />
                    <span className={css.checkWords}>
                      <span>{check.text}</span>
                      <span>
                        {check.by} checked this · {check.when} ·{" "}
                        {href ? (
                          <Link
                            href={href}
                            onClick={(event) => {
                              followRouteLink(
                                event,
                                href,
                                navigation.onNavigate,
                              );
                            }}
                          >
                            {check.proof}
                          </Link>
                        ) : (
                          check.proof
                        )}
                      </span>
                      {check.claim && <span>{check.claim}</span>}
                    </span>
                  </li>
                );
              })}
            </ul>
            <div className={css.effects}>
              <p>{request.achievement.effect}</p>
              <p>{request.achievement.spend}</p>
            </div>
          </>
        )}
      </div>
    );
  if (result) {
    const href = requestTargetHref(base, navigation, target);
    return (
      <ResultCard
        {...result}
        href={
          href &&
          (request.submittedVersion === undefined
            ? href.replace(/#.*$/u, "") + "#result"
            : requestHref({ ...request, target: { ...target, href } }))
        }
        onNavigate={navigation.onNavigate}
      />
    );
  }
  return null;
}

export type ConfirmationWords = {
  confirm: string;
  notYet: string;
  reason: DecisionReason;
};

export type PaymentWords = {
  approve: string;
  decline: string;
  reason: DecisionReason;
};

export type ProvideWords = {
  field: string;
  send: string;
};

function decisionsFor(
  request: Request,
  isProposal: boolean,
  confirmationWords?: ConfirmationWords,
  paymentWords?: PaymentWords,
):
  | {
      yes: string;
      verb: string;
      answer: string;
      others: readonly {
        label: string;
        verb: string;
        form?: DecisionReason;
        answer?: string;
      }[];
    }
  | undefined {
  const asker = request.asker;
  if (request.goalAction === "confirm")
    return {
      yes: confirmationWords?.confirm ?? "Confirm achieved",
      verb: "Confirmed",
      answer: "Achieved",
      others: [
        {
          label: confirmationWords?.notYet ?? "Not yet…",
          verb: "Not yet",
          form: confirmationWords?.reason ?? {
            label: "What remains?",
            variant: "required",
            options: [],
            hint: `${asker} gets your words at its next call.`,
            submit: "Keep goal open",
          },
        },
      ],
    };
  if (request.goalAction === "ownership")
    return {
      yes: "Accept",
      verb: "Accepted",
      answer: "Goal ownership",
      others: [
        { label: "Decline", verb: "Declined", answer: "Goal ownership" },
      ],
    };
  if (request.goalAction === "proposal")
    return {
      yes: "Approve proposal",
      verb: "Approved",
      answer: request.target.title,
      others: [
        {
          label: "Decline…",
          verb: "Declined",
          form: {
            label: "Why decline?",
            variant: "optional",
            options: [],
            submit: "Decline proposal",
          },
        },
      ],
    };
  if (isProposal)
    return {
      yes: "Approve change",
      verb: "Approved",
      answer: request.target.title,
      others: [
        {
          label: "Decline change",
          verb: "Declined",
          answer: request.target.title,
        },
      ],
    };
  if (request.kind === "Approval") {
    const values = [request.amount, request.payee && `to ${request.payee}`]
      .filter(Boolean)
      .join(" ");
    return {
      yes: paymentWords?.approve ?? (values ? `Approve ${values}` : "Approve"),
      verb: "Approved",
      answer:
        (!paymentWords && values) ||
        (shownTarget(request.target)?.title ?? request.question),
      others: [
        {
          label: paymentWords?.decline ?? "Decline…",
          verb: "Declined",
          form: paymentWords?.reason ?? {
            label: "Why decline?",
            variant: "optional",
            options: [],
            placeholder: `Goes back to ${asker}`,
            submit: request.amount ? "Decline payment" : "Decline approval",
          },
        },
      ],
    };
  }
}

function ProvideAnswer({
  request,
  words,
  decide,
  stacked,
  size,
  density,
  dialog,
  dialogShell,
  dialogCancel,
  children,
}: DialogPlacement & {
  request: Request;
  words?: ProvideWords;
  decide: (...details: Parameters<Decide>) => void;
  stacked?: boolean;
  size: NonNullable<ButtonProps["size"]>;
  density?: ButtonProps["density"];
  children?: SplitDecisionLayout;
}) {
  const [text, setText] = useState("");
  const id = useId();
  const formId = useId();
  const actions = (
    <ActionRow
      dialog={dialog}
      dialogShell={dialogShell}
      dialogCancel={dialogCancel}
      data-stacked={stacked || undefined}
    >
      <Button
        variant="primary"
        type="submit"
        form={children ? formId : undefined}
        size={size}
        density={density}
        disabled={!text.trim()}
      >
        {words?.send ?? `Send to ${request.asker}`}
      </Button>
    </ActionRow>
  );
  const fields = (
    <form
      id={children ? formId : undefined}
      className={css.editor}
      onSubmit={(event) => {
        event.preventDefault();
        if (text.trim()) decide("Provided", text.trim());
      }}
    >
      <label htmlFor={id}>{words?.field ?? "Text or a link"}</label>
      <Textarea
        id={id}
        rows={2}
        required
        value={text}
        onChange={(event) => {
          setText(event.target.value);
        }}
        onKeyDown={(event) => {
          if (
            event.key !== "Enter" ||
            event.shiftKey ||
            event.nativeEvent.isComposing ||
            event.defaultPrevented
          )
            return;
          event.preventDefault();
          event.currentTarget.form?.requestSubmit();
        }}
      />
      {!children && actions}
    </form>
  );
  return children ? children({ fields, actions }) : fields;
}

function stepUpHandoffHref(
  base: string,
  request: Request,
  navigation: RouteNavigation,
) {
  if (!needsStepUp(request) || !isReleased("step_up", navigation.released))
    return;
  const scope = request.stepUpScope;
  return allowedRouteHref(
    base,
    navigation,
    request.stepUpHref,
    ["request_link", "goal_link", "step_up_link"],
    { spaceId: scope?.spaceId ?? (request.target.spaceId || undefined) },
  );
}

/** A confirmation with no step-up page to go to, so only "Not yet…" stays. */
export function confirmBlocked(
  request: Request,
  navigation: RouteNavigation,
  base = "",
) {
  return (
    request.goalAction === "confirm" &&
    needsStepUp(request) &&
    !stepUpHandoffHref(base, request, navigation)
  );
}

// A step-up takes the actions over, except from a confirmation with nowhere to hand off.
function takenOver(request: Request, href: string | undefined) {
  return (
    needsStepUp(request) && Boolean(href || request.goalAction !== "confirm")
  );
}

export function hasDecisionActions({
  request,
  navigation,
  isDecisionAllowed = () => true,
  presentation,
  base = "",
}: {
  request: Request;
  navigation: RouteNavigation;
  isDecisionAllowed?: (verb: string) => boolean;
  presentation?: "record" | "compact-record" | "proposal";
  base?: string;
}) {
  const href = stepUpHandoffHref(base, request, navigation);
  if (takenOver(request, href)) return Boolean(href);
  if (request.goalAction === "provide") return isDecisionAllowed("Provided");
  const decisions = decisionsFor(request, presentation === "proposal");
  if (!decisions)
    return (
      isDecisionAllowed("Accepted") ||
      isDecisionAllowed("Changes requested") ||
      isDecisionAllowed("Declined")
    );
  return (
    isDecisionAllowed(decisions.verb) ||
    decisions.others.some((other) => isDecisionAllowed(other.verb))
  );
}

export function DecisionActions({
  request,
  phone,
  initialForm,
  stacked,
  presentation,
  decide,
  onConfirmGoal,
  confirmationWords,
  paymentWords,
  provideWords,
  handoffLabel,
  navigation,
  isDecisionAllowed = () => true,
  editorKeys,
  dialog,
  dialogShell,
  dialogCancel,
  children,
}: DialogPlacement & {
  request: Request;
  phone: boolean;
  initialForm?: number;
  stacked?: boolean;
  presentation?: "record" | "compact-record" | "proposal";
  decide: (...details: Parameters<Decide>) => void;
  onConfirmGoal?: () => void;
  confirmationWords?: ConfirmationWords;
  paymentWords?: PaymentWords;
  provideWords?: ProvideWords;
  handoffLabel?: string;
  navigation: RouteNavigation;
  isDecisionAllowed?: (verb: string) => boolean;
  editorKeys?: Readonly<Record<string, string>>;
  children?: SplitDecisionLayout;
}) {
  const t = useTranslations();
  const base = useContext(FrameWebBase);
  const [writing, setWriting] = useState(initialForm ?? -1);
  const buttons = useRef<HTMLElement>(null);
  const opened = useRef(initialForm ?? -1);
  const size = presentation
    ? "page-action"
    : stacked
      ? phone
        ? "touch"
        : "lg"
      : "md";
  const stickyFooter = presentation === "compact-record";
  const density = presentation ? "compact" : undefined;

  const stepUp = needsStepUp(request);
  const scope = request.stepUpScope;
  const href = stepUpHandoffHref(base, request, navigation);
  const handoff = href && (
    <Button
      render={<a href={href} />}
      onClick={(event) => {
        followRouteLink(event, href, navigation.onNavigate);
      }}
      variant="primary"
      size={size}
    >
      {handoffLabel ?? "Continue to approval"}
    </Button>
  );
  const finish = (actions: ReactNode, fields?: ReactNode) =>
    children ? children({ fields, actions }) : actions;

  if (
    dialog &&
    ((takenOver(request, href) && !scope) ||
      (handoff && request.goalAction === "provide"))
  )
    return finish(
      dialogShell ? (
        <>
          {handoff}
          {dialogCancel}
        </>
      ) : (
        <DialogFooter>
          {handoff}
          {dialogCancel}
        </DialogFooter>
      ),
    );
  if (takenOver(request, href) && !scope)
    return finish(
      handoff && presentation ? (
        <span className={css.recordHandoff}>{handoff}</span>
      ) : (
        handoff
      ),
    );
  if (request.goalAction === "provide") {
    if (handoff) return finish(handoff);
    if (!isDecisionAllowed("Provided")) return finish(null);
    return (
      <ProvideAnswer
        key={editorKeys?.Provided}
        request={request}
        words={provideWords}
        decide={decide}
        stacked={presentation ? phone : stacked}
        size={size}
        density={density}
        dialog={dialog}
        dialogShell={dialogShell}
        dialogCancel={dialogCancel}
      >
        {children}
      </ProvideAnswer>
    );
  }

  const decisions = decisionsFor(
    request,
    presentation === "proposal",
    confirmationWords,
    paymentWords,
  );
  if (!decisions) {
    const verbs: Record<ResultVerdict, string> = {
      accepted: "Accepted",
      changes: "Changes requested",
      declined: "Declined",
    };
    const review =
      request.review?.kind === "result" ? request.review.task : undefined;
    const hidden = review
      ? new Set(
          review.result.deliverables
            .filter(({ hidden }) => hidden.length)
            .map(({ id }) => id),
        ).size
      : 0;
    const meta = (
      <>
        {review?.verified_count.trim() && (
          <p className={css.evidence}>
            {t("web.requests.decisionView.reviewTested", {
              count: review.verified_count,
            })}
          </p>
        )}
        {hidden > 0 && (
          <p className={css.evidence}>
            {hidden} {hidden === 1 ? "file has" : "files have"} hidden text.
          </p>
        )}
      </>
    );
    return (
      <ResultVerdictActions
        editorKeys={
          editorKeys && {
            changes: editorKeys[verbs.changes],
            decline: editorKeys[verbs.declined],
          }
        }
        canAccept={!stepUp && isDecisionAllowed(verbs.accepted)}
        handoff={handoff}
        acceptLabel={
          request.review?.kind === "result"
            ? `Accept version ${String(request.review.task.result.version)}`
            : undefined
        }
        canRequestChanges={isDecisionAllowed(verbs.changes)}
        canDecline={isDecisionAllowed(verbs.declined)}
        asker={request.asker}
        currentTaskKey={
          request.target.section === "tasks"
            ? request.target.objectKey
            : undefined
        }
        phone={phone}
        stacked={stacked}
        actionSize={presentation ? size : undefined}
        actionDensity={presentation && !phone ? "compact" : undefined}
        stickyFooter={stickyFooter}
        dialog={dialog}
        dialogShell={dialogShell}
        dialogCancel={dialogCancel}
        initialMode={
          initialForm === 0
            ? "changes"
            : initialForm === 1
              ? "decline"
              : undefined
        }
        onDecide={(verdict, reason, pointer, details) => {
          const verb = verbs[verdict];
          decide(verb, reason ?? "", pointer, {
            ...details,
            reason,
            message: reason ? `${verb} · ${reason}` : undefined,
          });
        }}
      >
        {children
          ? ({ fields, actions }) =>
              children({
                fields:
                  review || hidden > 0 ? (
                    <>
                      {meta}
                      {fields}
                    </>
                  ) : (
                    fields
                  ),
                actions,
              })
          : ({ fields, actions }) => (
              <>
                {meta}
                {fields}
                {actions}
              </>
            )}
      </ResultVerdictActions>
    );
  }

  const { yes, verb, answer, others } = decisions;
  const form = others[writing];
  if (form?.form && isDecisionAllowed(form.verb))
    return (
      <ReasonForm
        key={editorKeys?.[form.verb] ?? form.verb}
        form={form.form}
        phone={phone}
        stacked={stacked}
        actionSize={presentation ? size : undefined}
        actionDensity={density}
        stickyFooter={stickyFooter}
        dialog={dialog}
        dialogShell={dialogShell}
        send={(reason) => {
          decide(form.verb, answer, false, {
            reason: reason || undefined,
            message: reason ? `${form.verb} · ${reason}` : undefined,
          });
        }}
        cancel={() => {
          setWriting(-1);
          requestAnimationFrame(() =>
            buttons.current
              ?.querySelector<HTMLElement>(
                `[data-decision-option="${String(opened.current)}"]`,
              )
              ?.focus(),
          );
        }}
      >
        {children}
      </ReasonForm>
    );

  const showPrimary = !stepUp && isDecisionAllowed(verb);
  const visibleOthers = others.filter((other) => isDecisionAllowed(other.verb));
  if (!handoff && !showPrimary && visibleOthers.length === 0 && !dialogCancel)
    return finish(null);

  return finish(
    <ActionRow
      ref={buttons}
      dialog={dialog}
      dialogShell={dialogShell}
      dialogCancel={dialogCancel}
      data-stacked={stacked || undefined}
    >
      {handoff}
      {showPrimary && (
        <Button
          variant="primary"
          size={size}
          density={density}
          data-decision-verb={verb}
          onClick={(event) => {
            if (request.goalAction === "confirm" && onConfirmGoal)
              onConfirmGoal();
            else decide(verb, answer, event.detail > 0);
          }}
        >
          {yes}
        </Button>
      )}
      {others.map(
        (other, index) =>
          isDecisionAllowed(other.verb) && (
            <Button
              key={other.verb}
              data-decision-option={index}
              size={size}
              density={density}
              onClick={(event) => {
                if (!other.form) {
                  decide(other.verb, other.answer ?? "", event.detail > 0);
                  return;
                }
                opened.current = index;
                setWriting(index);
              }}
            >
              {other.label}
            </Button>
          ),
      )}
    </ActionRow>,
  );
}
