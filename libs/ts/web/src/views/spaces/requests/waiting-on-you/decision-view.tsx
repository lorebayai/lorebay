"use client";

import { useTranslations } from "#translator";
import { Button, type ButtonProps } from "@lorebay/ui/button";
import { isTextRead, ReadFirstButton } from "@lorebay/ui/read-first";
import { CheckPip, CheckPipsTrack } from "@lorebay/ui/check-pips";
import { DialogFooter } from "@lorebay/ui/dialog";
import { FieldError } from "@lorebay/ui/field";
import { useFormats } from "@lorebay/ui/format";
import { Link } from "@lorebay/ui/link";
import { isolateValues, LtrValue, DotValues } from "@lorebay/ui/ltr-value";
import type { Translate } from "@lorebay/ui/messages";
import { SheetBand } from "@lorebay/ui/sheet-band";
import { Textarea } from "@lorebay/ui/textarea";
import { useContext, useId, useRef, useState, type ReactNode } from "react";
import { isReleased } from "../../../../capabilities";
import { FrameWebBase } from "../../../../shell/app-frame";
import { useKeptDraft } from "../../../../shell/kept-draft";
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
import { usePressHold } from "../use-press-hold";
import {
  ActionRow,
  type DialogPlacement,
  type SplitDecisionLayout,
} from "./action-row";
import {
  emptyReason,
  ReasonForm,
  type DecisionReason,
  type ReasonDraft,
} from "./decision-reason";
import { proofSource } from "../step-up/evidence";
import { ResultCard } from "./result-card";
import { TermWords } from "./review-evidence";
import { ResultVerdictActions, type ResultVerdict } from "./result-verdict";
import css from "./decision-view.module.css";

export function receiptVerbKey(verb: string) {
  return verb.replaceAll(" ", "_");
}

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
  const t = useTranslations();
  const { list } = useFormats();
  const base = useContext(FrameWebBase);
  const href =
    navigation && target && requestTargetHref(base, navigation, target);
  const terms = [payee, period].filter((part): part is string => Boolean(part));
  return (
    <div className={css.approval} data-focused={focused || undefined}>
      <div className={css.approvalTerms}>
        <strong>
          <LtrValue>{amount}</LtrValue>
        </strong>
        <span dir="auto">{list(terms, "dot")}</span>
      </div>
      {gate && (
        <p className={css.evidence} dir="auto">
          {focused
            ? t.rich("web.requests.decisionView.askBeforeGate", {
                hasKey: target?.objectKey ? "yes" : "no",
                key: () =>
                  href ? (
                    <Link
                      href={href}
                      onClick={(event) => {
                        followRouteLink(event, href, navigation.onNavigate);
                      }}
                    >
                      {target.objectKey}
                    </Link>
                  ) : (
                    target?.objectKey
                  ),
                g: () => isolateValues(gate),
                strong: (chunks) => <strong>{chunks}</strong>,
                q: (chunks) => <q dir="auto">{chunks}</q>,
              })
            : isolateValues(gate)}
        </p>
      )}
    </div>
  );
}

// The server sends an evidence address and who attached it as one line.
function EvidenceLine({
  line,
  base,
  navigation,
  spaceId,
}: {
  line: string;
  base: string;
  navigation: RouteNavigation;
  spaceId: string | undefined;
}) {
  const [address = "", ...attached] = line.split(" · ");
  const link = /^https?:\/\/[^\s\p{Cc}]+$/iu.test(address)
    ? proofSource(base, navigation, spaceId, address)
    : undefined;
  if (!link) return line;
  return (
    <>
      <Link
        href={link.href}
        onClick={
          link.local
            ? (event) => {
                followRouteLink(event, link.href, navigation.onNavigate);
              }
            : undefined
        }
      >
        <bdi>{address}</bdi>
      </Link>
      {attached.map((part) => ` · ${part}`)}
    </>
  );
}

export function DecisionEvidence({
  request,
  navigation,
  sheet,
  skipPayment,
  hideResultName,
  settled,
}: {
  request: Request;
  navigation: RouteNavigation;
  /** Bands what is decided on the request's sheet, with its why after the band. */
  sheet?: { why?: ReactNode };
  /** True when the caller renders ApprovalBlock in place of PaymentEvidence. */
  skipPayment?: boolean;
  /** True when the request heading already prints the result's name. */
  hideResultName?: boolean;
  settled?: boolean;
}) {
  const t = useTranslations();
  const { number } = useFormats();
  const base = useContext(FrameWebBase);
  const { amount, result, target, askBefore, goalFact } = request;
  const banded = (content: ReactNode) =>
    sheet ? (
      <>
        <SheetBand className={css.banded}>{content}</SheetBand>
        {sheet.why}
      </>
    ) : (
      content
    );
  if (request.achievementChecks?.length)
    return (
      <>
        {sheet?.why}
        <ul
          className={css.checks}
          data-single
          data-quiet=""
          aria-label={t("web.requests.decisionView.checksLabel")}
        >
          {request.achievementChecks.map(
            ({ key, wording, evidence, source }) => (
              <li key={key}>
                <div className={css.checkWords}>
                  <span>
                    {key} · <TermWords value={wording} />
                  </span>
                  <span dir="auto">{source}</span>
                  {evidence.length > 0 && (
                    <ul
                      aria-label={t("web.requests.decisionView.evidenceLabel")}
                    >
                      {evidence.map((line, index) => (
                        <li key={index} dir="auto">
                          <EvidenceLine
                            line={line}
                            base={base}
                            navigation={navigation}
                            spaceId={target.spaceId}
                          />
                        </li>
                      ))}
                    </ul>
                  )}
                </div>
              </li>
            ),
          )}
        </ul>
      </>
    );
  if (amount && !skipPayment)
    return banded(
      <PaymentEvidence
        amount={amount}
        payee={request.payee}
        period={request.approvalPeriod}
        gate={askBefore}
      />,
    );
  if (goalFact) {
    const terms = (
      <div className={css.approvalTerms}>
        <strong>
          {goalFact.passed === goalFact.total
            ? t("web.requests.decisionView.allChecksPass", {
                total: number(goalFact.total, { useGrouping: false }),
                totalNumber: goalFact.total,
              })
            : t("web.requests.decisionView.someChecksPass", {
                passed: number(goalFact.passed, { useGrouping: false }),
                total: number(goalFact.total, { useGrouping: false }),
                totalNumber: goalFact.total,
              })}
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
            values={[
              target.title,
              goalFact.owner,
              t("web.requests.decisionView.dueDate", { date: goalFact.due }),
            ]}
          />
        </span>
      </div>
    );
    return (
      <div className={css.approval}>
        {banded(terms)}
        {request.achievement && (
          <>
            <ul
              className={css.checks}
              aria-label={t("web.requests.decisionView.checksLabel")}
            >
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
                        {t.rich("web.requests.decisionView.checkConfirmedBy", {
                          by: check.by,
                          when: check.when,
                          checker: (chunks) => <bdi>{chunks}</bdi>,
                          proof: () =>
                            href ? (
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
                            ),
                        })}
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
  }
  if (result) {
    const href = requestTargetHref(base, navigation, target);
    const resultHref =
      href &&
      (request.submittedVersion === undefined
        ? href.replace(/#.*$/u, "") + "#result"
        : requestHref({ ...request, target: { ...target, href } }));
    const hasEvidence = Boolean(result.preview || result.checks || result.fact);
    if (hideResultName && !hasEvidence && !resultHref) return sheet?.why;
    const linkOnly = settled && hideResultName && !hasEvidence;
    const card = (
      <ResultCard
        {...result}
        hideName={hideResultName}
        href={resultHref}
        onNavigate={navigation.onNavigate}
        linkOnly={linkOnly}
      />
    );
    return linkOnly ? (
      <>
        {card}
        {sheet?.why}
      </>
    ) : (
      banded(card)
    );
  }
  return sheet?.why;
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
  t: Translate,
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
  const asker = `\u2068${request.askerLabel ?? request.asker}\u2069`;
  if (request.goalAction === "confirm")
    return {
      yes:
        confirmationWords?.confirm ??
        t("web.requests.decisionView.confirmAchieved"),
      verb: "Confirmed",
      answer: t("web.requests.decisionView.achieved"),
      others: [
        {
          label:
            confirmationWords?.notYet ??
            t("web.requests.decisionView.notYetEllipsis"),
          verb: "Not yet",
          form: confirmationWords?.reason ?? {
            label: t("web.requests.decisionView.whatRemains"),
            variant: "required",
            options: [],
            hint: t("web.requests.decisionView.askerNextCall", { asker }),
            submit: t("web.requests.decisionView.keepGoalOpen"),
          },
        },
      ],
    };
  if (request.goalAction === "ownership")
    return {
      yes: t("web.requests.decisionView.accept"),
      verb: "Accepted",
      answer: t("web.requests.decisionView.goalOwnership"),
      others: [
        {
          label: t("web.requests.decisionView.decline"),
          verb: "Declined",
          answer: t("web.requests.decisionView.goalOwnership"),
        },
      ],
    };
  if (
    request.goalAction === "proposal" ||
    request.goalAction === "change" ||
    request.goalAction === "dismiss"
  )
    return {
      yes:
        request.goalAction === "proposal"
          ? t("web.requests.decisionView.approveProposal")
          : t("web.requests.decisionView.approveChange"),
      verb: "Approved",
      answer: request.target.title,
      others: [
        request.goalAction === "dismiss"
          ? {
              label: t("web.requests.decisionView.dismissChange"),
              verb: "Dismissed",
              answer: request.target.title,
            }
          : {
              label: t("web.requests.decisionView.declineEllipsis"),
              verb: "Declined",
              form: {
                label: t("web.requests.decisionView.whyDecline"),
                variant: "optional",
                options: [],
                submit: t("web.requests.decisionView.declineProposal"),
              },
            },
      ],
    };
  if (isProposal)
    return {
      yes: t("web.requests.decisionView.approveChange"),
      verb: "Approved",
      answer: request.target.title,
      others: [
        {
          label: t("web.requests.decisionView.declineChange"),
          verb: "Declined",
          answer: request.target.title,
        },
      ],
    };
  if (request.kind === "Approval") {
    const values =
      !request.approval && request.amount && request.payee
        ? t("web.requests.decisionView.amountToPayee", {
            amount: request.amount,
            payee: `\u2068${request.payee}\u2069`,
          })
        : !request.approval && request.payee
          ? t("web.requests.decisionView.toPayee", {
              payee: `\u2068${request.payee}\u2069`,
            })
          : (!request.approval && request.amount) || "";
    const yes = paymentWords?.approve ?? t("web.requests.decisionView.approve");
    return {
      yes,
      verb: "Approved",
      answer:
        (!paymentWords && values) ||
        (shownTarget(request.target)?.title ?? request.question),
      others: [
        {
          label:
            paymentWords?.decline ??
            t(
              request.approval
                ? "web.requests.decisionView.decline"
                : "web.requests.decisionView.declineEllipsis",
            ),
          verb: "Declined",
          form: paymentWords?.reason ?? {
            label: t("web.requests.decisionView.whyDecline"),
            variant: "optional",
            options: [],
            placeholder: t("web.requests.decisionView.goesBackTo", { asker }),
            submit: t(
              request.approval
                ? "web.requests.decisionView.decline"
                : "web.requests.decisionView.declineApproval",
            ),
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
  size: NonNullable<ButtonProps["size"]>;
  density?: ButtonProps["density"];
  children?: SplitDecisionLayout;
}) {
  const t = useTranslations();
  const [text, setText] = useState("");
  const [invalidSubmit, setInvalidSubmit] = useState(false);
  const id = useId();
  const formId = useId();
  const actions = (
    <ActionRow
      dialog={dialog}
      dialogShell={dialogShell}
      dialogCancel={dialogCancel}
    >
      <Button
        variant="primary"
        type="submit"
        form={children ? formId : undefined}
        size={size}
        density={density}
        disabled={!text.trim()}
      >
        {words?.send ??
          t("web.requests.decisionView.sendTo", {
            asker: `\u2068${request.askerLabel ?? request.asker}\u2069`,
          })}
      </Button>
    </ActionRow>
  );
  const fields = (
    <form
      id={children ? formId : undefined}
      noValidate
      className={css.editor}
      onSubmit={(event) => {
        event.preventDefault();
        if (!text.trim()) {
          setInvalidSubmit(true);
          return;
        }
        decide("Provided", text.trim());
      }}
    >
      <label htmlFor={id}>
        {words?.field ?? t("web.requests.decisionView.textOrLink")}
      </label>
      <Textarea
        id={id}
        rows={2}
        required
        value={text}
        onChange={(event) => {
          if (invalidSubmit) setInvalidSubmit(false);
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
      {invalidSubmit && !text.trim() && (
        <FieldError role="alert">
          {t("web.requests.decisionView.provideRequired")}
        </FieldError>
      )}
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

/** A confirmation with no step-up page to go to, so only "Not yet" stays. */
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
  t,
  request,
  navigation,
  isDecisionAllowed = () => true,
  presentation,
  base = "",
}: {
  t: Translate;
  request: Request;
  navigation: RouteNavigation;
  isDecisionAllowed?: (verb: string) => boolean;
  presentation?: "record" | "compact-record" | "proposal";
  base?: string;
}) {
  const href = stepUpHandoffHref(base, request, navigation);
  if (takenOver(request, href) && !request.stepUpScope) return Boolean(href);
  if (request.goalAction === "provide")
    return Boolean(href) || isDecisionAllowed("Provided");
  if (href) return true;
  const decisions = decisionsFor(t, request, presentation === "proposal");
  if (!decisions)
    return (
      isDecisionAllowed("Accepted") ||
      isDecisionAllowed("Changes requested") ||
      isDecisionAllowed("Declined")
    );
  return (
    (!needsStepUp(request) && isDecisionAllowed(decisions.verb)) ||
    decisions.others.some((other) => isDecisionAllowed(other.verb))
  );
}

export function DecisionActions({
  request,
  phone,
  initialForm,
  stacked,
  presentation,
  decide: send,
  onConfirmGoal,
  confirmationWords,
  paymentWords,
  provideWords,
  handoffLabel,
  navigation,
  isDecisionAllowed = () => true,
  editorKeys,
  declineDraft,
  keepDecline,
  textKey,
  needsRest,
  onShowRest,
  restLabel,
  dialog,
  dialogShell,
  dialogCancel,
  children,
}: DialogPlacement & {
  request: Request;
  phone: boolean;
  initialForm?: number;
  stacked?: boolean;
  presentation?: "record" | "compact-record" | "proposal" | "card";
  decide: (...details: Parameters<Decide>) => void;
  onConfirmGoal?: () => void;
  confirmationWords?: ConfirmationWords;
  paymentWords?: PaymentWords;
  provideWords?: ProvideWords;
  handoffLabel?: string;
  navigation: RouteNavigation;
  isDecisionAllowed?: (verb: string) => boolean;
  editorKeys?: Readonly<Record<string, string>>;
  declineDraft?: ReasonDraft;
  keepDecline?: boolean;
  textKey?: string;
  needsRest?: boolean;
  onShowRest?: (opener: HTMLElement | null) => void;
  restLabel?: string;
  children?: SplitDecisionLayout;
}) {
  const t = useTranslations();
  const { number } = useFormats();
  const base = useContext(FrameWebBase);
  const [picked, setWriting] = useState(initialForm);
  const keptAs = request.recordId ?? request.id;
  const [ownReason, setOwnReason] = useKeptDraft(keptAs, "reason", emptyReason);
  const kept = declineDraft?.value ?? ownReason;
  // Latched, so deleting kept words leaves their form open.
  const [reopened, setReopened] = useState(false);
  if (!reopened && (kept.text || kept.selectedId)) setReopened(true);
  const tooSoon = usePressHold(request.id);
  const decide = (...details: Parameters<Decide>) => {
    if (!tooSoon(details[2])) send(...details);
  };
  const buttons = useRef<HTMLElement>(null);
  const primaryButtonRef = useRef<HTMLButtonElement>(null);
  const opened = useRef(initialForm ?? -1);
  const size = presentation
    ? "page-action"
    : stacked
      ? phone
        ? "touch"
        : "lg"
      : "md";
  const stickyFooter = presentation === "compact-record";
  const density =
    presentation && presentation !== "card" ? "compact" : undefined;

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
      {handoffLabel ?? t("web.requests.decisionView.continueToApproval")}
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
      handoff && (
        <ActionRow compact={stickyFooter}>
          {presentation ? (
            <span className={css.recordHandoff}>{handoff}</span>
          ) : (
            handoff
          )}
        </ActionRow>
      ),
    );
  if (request.goalAction === "provide") {
    if (handoff)
      return finish(<ActionRow compact={stickyFooter}>{handoff}</ActionRow>);
    if (!isDecisionAllowed("Provided")) return finish(null);
    return (
      <ProvideAnswer
        key={editorKeys?.Provided}
        request={request}
        words={provideWords}
        decide={decide}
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
    t,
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
    const checked = review
      ? review.result.verified.filter(({ state }) => state === "checked").length
      : 0;
    const total = review ? review.result.verified.length : 0;
    const hidden = review
      ? new Set(
          review.result.deliverables
            .filter(({ hidden }) => hidden.length)
            .map(({ id }) => id),
        ).size
      : 0;
    const meta = (
      <>
        {review && total > 0 && (
          <p className={css.evidence}>
            {t("web.requests.decisionView.reviewTested", {
              checked: number(checked, { useGrouping: false }),
              total: number(total, { useGrouping: false }),
              totalNumber: total,
            })}
          </p>
        )}
        {hidden > 0 && (
          <p className={css.evidence}>
            {t("web.requests.decisionView.filesWithHiddenText", {
              count: number(hidden, { useGrouping: false }),
              countNumber: hidden,
            })}
          </p>
        )}
      </>
    );
    return (
      <ResultVerdictActions
        keptAs={request.recordId ?? request.id}
        editorKeys={
          editorKeys && {
            changes: editorKeys[verbs.changes],
            decline: editorKeys[verbs.declined],
          }
        }
        canAccept={!stepUp && isDecisionAllowed(verbs.accepted)}
        textKey={textKey}
        handoff={handoff}
        acceptLabel={
          request.review?.kind === "result"
            ? t("web.requests.decisionView.acceptVersion", {
                version: number(request.review.task.result.version, {
                  useGrouping: false,
                }),
              })
            : undefined
        }
        canRequestChanges={isDecisionAllowed(verbs.changes)}
        canDecline={isDecisionAllowed(verbs.declined)}
        asker={review?.agent.name ?? request.askerLabel ?? request.asker}
        agentGone={review?.agent_active === false}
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
        compact={stickyFooter}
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
            message: reason
              ? t("web.requests.decisionView.verdictWithReason", {
                  verb: receiptVerbKey(verb),
                  fallback: verb,
                  reason,
                })
              : undefined,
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
  const held = declineDraft ?? {
    value: ownReason,
    onValueChange: setOwnReason,
    focus: true,
  };
  // A reason kept from before a reload opens its form again, without taking focus.
  const writing =
    picked ?? (reopened ? others.findIndex((option) => option.form) : -1);
  const form = keepDecline
    ? others.find((option) => option.verb === "Declined")
    : others[writing];
  if (form?.form && (keepDecline || isDecisionAllowed(form.verb)))
    return (
      <ReasonForm
        key={editorKeys?.[form.verb] ?? form.verb}
        form={form.form}
        draft={{ ...held, focus: held.focus && picked !== undefined }}
        readOnly={keepDecline}
        phone={phone}
        stacked={stacked}
        actionSize={presentation ? size : undefined}
        actionDensity={density}
        stickyFooter={stickyFooter}
        compact={stickyFooter}
        dialog={dialog}
        dialogShell={dialogShell}
        send={(reason) => {
          decide(form.verb, answer, false, {
            reason: reason || undefined,
            message: reason
              ? t("web.requests.decisionView.verdictWithReason", {
                  verb: receiptVerbKey(form.verb),
                  fallback: form.verb,
                  reason,
                })
              : undefined,
          });
        }}
        cancel={() => {
          held.onValueChange(emptyReason);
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
      compact={stickyFooter}
      desktopPair={presentation === "card" && !phone}
    >
      {handoff}
      {showPrimary && (
        <ReadFirstButton
          ref={primaryButtonRef}
          textKey={textKey}
          needsRest={needsRest}
          onShowRest={
            onShowRest
              ? () => {
                  onShowRest(primaryButtonRef.current);
                }
              : undefined
          }
          restLabel={restLabel}
          showRestCue={presentation === "card" || Boolean(restLabel)}
          variant="primary"
          size={size}
          density={density}
          data-decision-verb={verb}
          onClick={(event) => {
            if (!isTextRead(textKey)) return;
            const pointer = event.detail > 0;
            if (request.goalAction !== "confirm" || !onConfirmGoal)
              decide(verb, answer, pointer);
            else if (!tooSoon(pointer)) onConfirmGoal();
          }}
        >
          {yes}
        </ReadFirstButton>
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
