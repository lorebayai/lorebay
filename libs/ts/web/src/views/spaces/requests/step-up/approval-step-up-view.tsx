"use client";

import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import { FactList } from "@lorebay/ui/fact-list";
import { isolateValues, LtrValue } from "@lorebay/ui/ltr-value";
import { Notice } from "@lorebay/ui/notice";
import { OutcomeLine, type WriteOutcome } from "@lorebay/ui/outcome-line";
import {
  isTextRead,
  ReadFirstButton,
  readFirstKey,
  TextEnd,
  useTextRead,
} from "@lorebay/ui/read-first";
import { scrollFadeClass, useBlockScrollFade } from "@lorebay/ui/scroll-area";
import { Skeleton } from "@lorebay/ui/skeleton";
import { PasswordStep } from "@lorebay/ui/step-up-gate";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import { useEffect, useRef, useState, type ReactNode } from "react";
import {
  followRouteLink,
  type RouteNavigation,
} from "../../../../shell/route-navigation";
import { ApprovalBlock } from "../approval-block";
import {
  ApprovalQuestionBody,
  partitionApprovalRows,
} from "../waiting-on-you/approval-question";
import { ReasonForm } from "../waiting-on-you/decision-reason";
import type {
  ApprovalStepUpModel,
  RuleStepUpCardState,
  RuleStepUpSignInNotice,
} from "./rule-step-up-model";
import { SheetDetails, TargetLink } from "./evidence";
import {
  resolveDeclineError,
  SheetActions,
  StepUpRefusal,
  StepUpShell,
  useRequestFactRows,
  useStepUpCardFocus,
} from "./step-up-shell";
import cardCss from "./rule-step-up.module.css";

const MAX_INLINE_APPROVAL_ROWS = 5;

export function ApprovalStepUpView({
  model,
  phone,
  online,
  refreshFailed,
  signInNotice,
  decisionStatus,
  nextRequestHref,
  detailsOpen,
  loading = false,
  navigation,
  card,
  onApprove,
  onDecline,
  onMode,
  onPassword,
  onClearError,
  onRetryOnline,
  onReload,
}: {
  model: ApprovalStepUpModel;
  phone: boolean;
  online: boolean;
  refreshFailed?: boolean;
  signInNotice?: RuleStepUpSignInNotice;
  decisionStatus?: WriteOutcome;
  nextRequestHref?: string;
  detailsOpen?: boolean;
  loading?: boolean;
  navigation: RouteNavigation;
  card: RuleStepUpCardState;
  onApprove: () => void;
  onDecline: (reason?: string) => void;
  onMode: (mode: RuleStepUpCardState["mode"]) => void;
  onPassword: (value: string) => void;
  onClearError: () => void;
  onRetryOnline?: () => void;
  onReload?: () => void;
}) {
  const t = useTranslations();
  const pending = model.status === "pending";
  const isPasswordStep =
    pending &&
    !model.readOnly &&
    !refreshFailed &&
    card.mode === "confirming" &&
    card.needsPassword;
  const isDeclining =
    pending && !model.readOnly && !refreshFailed && card.mode === "declining";
  const heading = useRef<HTMLHeadingElement | null>(null);
  const passwordField = useRef<HTMLDivElement | null>(null);
  const foldedDetailsRef = useRef<HTMLDivElement | null>(null);
  const previousPending = useRef(pending);
  const [detailsExpanded, setDetailsExpanded] = useState(Boolean(detailsOpen));
  const scrollFadeRef = useBlockScrollFade(true);

  const { bindCard, pendingFocusRef } = useStepUpCardFocus(
    [{ id: model.requestId, kind: pending ? "open" : "decided" }],
    { [model.requestId]: card },
  );
  const passwordRefusal =
    isPasswordStep &&
    (card.refusal?.code === "sign_in.locked" ||
      card.refusal?.code === "step_up.password_mismatch")
      ? card.refusal
      : undefined;
  const passwordError =
    passwordRefusal?.code === "step_up.password_mismatch"
      ? t("web.stepUp.wrongPasswordSingle")
      : passwordRefusal?.code === "sign_in.locked"
        ? passwordRefusal.retryAtLabel
          ? t("web.stepUp.lockedRetryAt", {
              time: passwordRefusal.retryAtLabel,
            })
          : resolveDeclineError(t, passwordRefusal)
        : undefined;

  useEffect(() => {
    if (previousPending.current && !pending) heading.current?.focus();
    previousPending.current = pending;
  }, [pending]);

  useEffect(() => {
    if (passwordRefusal) passwordField.current?.querySelector("input")?.focus();
  }, [passwordRefusal]);

  const disabled = !online || card.pending;
  const resolution = model.resolution;
  const { overflowRows, moneyCount } = partitionApprovalRows(
    model.values,
    model.serverActed ? undefined : MAX_INLINE_APPROVAL_ROWS,
  );
  const hasMoney = moneyCount > 0;
  const isOwnReceipt = Boolean(
    !pending && resolution && model.resolvedByViewer,
  );
  const isOtherOrGone = !pending && !isOwnReceipt;
  const move = (target: "confirm" | "decline" | "continue" | "settled") => {
    pendingFocusRef.current = { changeId: model.requestId, target };
  };
  const readKey = readFirstKey(
    "approval-step-up",
    model.spaceId ?? "",
    model.requestId,
    String(model.approveVersion ?? 0),
    model.approvePreview ?? "",
    model.gateWording ?? model.gate,
    model.action,
    JSON.stringify(model.values),
    JSON.stringify(model.preview ?? []),
  );
  const foldedReadKey = readFirstKey(readKey, "folded");
  const hasOverflow =
    pending &&
    !model.serverActed &&
    !model.readOnly &&
    !refreshFailed &&
    overflowRows.length > 0;
  const mainBodyRead = useTextRead(hasOverflow ? readKey : undefined) === true;
  const foldedRead =
    useTextRead(hasOverflow ? foldedReadKey : undefined) === true;
  const baseRows = useRequestFactRows(model.opener, model.hears);
  const overflowDetailRows: { id: string; label: string; value: ReactNode }[] =
    [];
  if (pending && !model.serverActed && overflowRows.length > 0) {
    for (const [index, row] of overflowRows.entries()) {
      overflowDetailRows.push({
        id: `fact-${String(index)}`,
        label: row.name,
        value: <bdi>{isolateValues(row.value, "", true)}</bdi>,
      });
    }
  }
  const otherDetailRows: { id: string; label: string; value: ReactNode }[] = [];
  if (model.meanwhile) {
    otherDetailRows.push({
      id: "meanwhile",
      label: t("web.stepUp.meanwhileLabel"),
      value: <bdi>{isolateValues(model.meanwhile)}</bdi>,
    });
  }
  if (model.requestKey) {
    otherDetailRows.push({
      id: "request-key",
      label: t("web.stepUp.requestKeyLabel"),
      value: <LtrValue>{model.requestKey}</LtrValue>,
    });
  }
  if (model.age) {
    otherDetailRows.push({
      id: "age",
      label: t("web.stepUp.asked"),
      value: <bdi>{model.age}</bdi>,
    });
  }
  if (model.target.title || model.target.objectKey) {
    otherDetailRows.push({
      id: "target",
      label: t("web.stepUp.targetLabel"),
      value: (
        <TargetLink
          target={model.target}
          showKey={Boolean(model.target.objectKey)}
          navigation={navigation}
        />
      ),
    });
  }
  otherDetailRows.push(...baseRows);

  const declineDetail =
    resolution &&
    resolution.decision === "decline_request" &&
    resolution.outcome !== "Declined"
      ? resolution.outcome
      : undefined;

  const title = loading
    ? t("web.stepUp.loading")
    : !pending
      ? resolution?.decision === "approve_request"
        ? isOwnReceipt
          ? t(
              hasMoney
                ? "web.stepUp.approvedPaymentTitle"
                : "web.stepUp.approvedTitle",
            )
          : resolution.by?.name
            ? t(
                hasMoney
                  ? "web.stepUp.answeredElsewhereApprovedPayment"
                  : "web.stepUp.answeredElsewhereApproved",
                { name: resolution.by.name },
              )
            : t("web.requestStepUp.dialog.decidedApproved")
        : resolution?.decision === "decline_request"
          ? isOwnReceipt
            ? t(
                hasMoney
                  ? "web.stepUp.declinedPaymentTitle"
                  : "web.stepUp.declinedTitle",
              )
            : resolution.by?.name
              ? t(
                  hasMoney
                    ? "web.stepUp.answeredElsewhereDeclinedPayment"
                    : "web.stepUp.answeredElsewhereDeclined",
                  { name: resolution.by.name },
                )
              : t("web.requestStepUp.dialog.decidedRejected")
          : model.status === "withdrawn"
            ? t("web.stepUp.tookBackTitle", { name: model.asker.name })
            : t("web.stepUp.decidedStale")
      : model.action.trim() || t("web.stepUp.approvalGateTitle");

  const nextHref = nextRequestHref ?? model.inboxHref;
  const nextLabel = nextRequestHref
    ? t("web.stepUp.nextRequest")
    : t("web.stepUp.backToInbox");
  const nextButton = nextHref ? (
    <Button
      variant="primary"
      size="answer"
      render={<a href={nextHref} />}
      onClick={(event) => {
        followRouteLink(event, nextHref, navigation.onNavigate);
      }}
    >
      {nextLabel}
    </Button>
  ) : null;

  const receiptOutcome =
    resolution?.decision === "decline_request"
      ? (declineDetail ?? t("web.stepUp.youDeclinedIt"))
      : t("web.stepUp.youApprovedIt");

  if (loading) {
    return (
      <StepUpShell
        model={model}
        kind="approval"
        title={title}
        visuallyHiddenTitle
        hideTopActions
        online={online}
        allDecided={false}
        navigation={navigation}
        frame={{
          heading,
          who: null,
          className: [cardCss.rulePage, cardCss.approvalPage]
            .filter(Boolean)
            .join(" "),
        }}
      >
        <div aria-busy className={cardCss.loadingStack}>
          <VisuallyHidden role="status">
            {t("web.stepUp.loading")}
          </VisuallyHidden>
          <Skeleton className={cardCss.loadingFigure} />
          <Skeleton shape="block" />
          <Skeleton shape="block" />
        </div>
      </StepUpShell>
    );
  }

  return (
    <StepUpShell
      model={model}
      kind="approval"
      title={title}
      provenanceWording={isOwnReceipt ? "hasBeenTold" : "asks"}
      hideTopActions={isOtherOrGone}
      online={online}
      allDecided={!pending}
      refreshFailed={refreshFailed}
      signInNotice={signInNotice}
      navigation={navigation}
      onRetryOnline={onRetryOnline}
      onReload={onReload}
      frame={{
        heading,
        ...(isOtherOrGone
          ? {
              who: null,
              className: [
                cardCss.rulePage,
                cardCss.approvalPage,
                cardCss.answeredElsewhere,
              ]
                .filter(Boolean)
                .join(" "),
            }
          : {}),
      }}
    >
      <div ref={bindCard(model.requestId)} className={cardCss.change}>
        <div className={cardCss.scrollWrap}>
          <div
            ref={scrollFadeRef}
            className={[cardCss.scrollBody, scrollFadeClass].join(" ")}
          >
            {pending && model.readOnly && (
              <Notice tone="warning">
                {t("web.goalStepUp.readOnlyNotice")}
              </Notice>
            )}
            {pending && (
              <>
                {model.serverActed ? (
                  <ApprovalBlock
                    values={model.values}
                    preview={model.preview}
                  />
                ) : (
                  <ApprovalQuestionBody
                    values={model.values}
                    preview={model.preview}
                    gateWording={model.gateWording}
                    askerName={model.asker.name}
                    maxInlineRows={MAX_INLINE_APPROVAL_ROWS}
                    showConsequence={!model.readOnly && !refreshFailed}
                    compact={isPasswordStep || isDeclining}
                  />
                )}
                {!model.readOnly && !isPasswordStep && !isDeclining && (
                  <TextEnd textKey={readKey} />
                )}
              </>
            )}
            {isOwnReceipt && (
              <div className={cardCss.receiptRow} role="status">
                <span dir="auto">{receiptOutcome}</span>
                {model.time && (
                  <span className={cardCss.receiptTime}>
                    <bdi>{model.time}</bdi>
                  </span>
                )}
              </div>
            )}
            {isOtherOrGone && (
              <>
                {model.status === "withdrawn" && model.action.trim() && (
                  <p className={cardCss.answeredMeta} dir="auto">
                    <q>{isolateValues(model.action)}</q>
                  </p>
                )}
                {model.time && (
                  <p className={cardCss.answeredMeta} role="status">
                    <bdi>{model.time}</bdi>
                  </p>
                )}
                {!resolution &&
                  (model.reason || model.status === "withdrawn") && (
                    <p className={cardCss.answeredMeta} dir="auto">
                      {model.reason ?? t("web.stepUp.withdrawnDetail")}
                    </p>
                  )}
                {resolution && declineDetail && (
                  <p className={cardCss.answeredMeta} dir="auto">
                    {declineDetail}
                  </p>
                )}
              </>
            )}
            {!isPasswordStep &&
              !isDeclining &&
              !isOtherOrGone &&
              (overflowDetailRows.length > 0 || otherDetailRows.length > 0) && (
                <SheetDetails
                  inPlace
                  open={detailsExpanded}
                  onOpenChange={setDetailsExpanded}
                  label={t("web.requests.requestDetail.seeDetails")}
                >
                  {overflowDetailRows.length > 0 && (
                    <div ref={foldedDetailsRef}>
                      <FactList variant="sheet" facts={overflowDetailRows} />
                      {hasOverflow && <TextEnd textKey={foldedReadKey} />}
                    </div>
                  )}
                  {otherDetailRows.length > 0 && (
                    <FactList variant="sheet" facts={otherDetailRows} />
                  )}
                </SheetDetails>
              )}
            {!passwordRefusal && (
              <StepUpRefusal refusal={card.refusal} onReload={onReload} />
            )}
            <OutcomeLine
              outcome={
                resolution && decisionStatus?.kind === "accepted"
                  ? undefined
                  : decisionStatus
              }
            />
          </div>
        </div>
        {!pending ? (
          isOtherOrGone ? (
            nextButton && (
              <div className={cardCss.answeredActions}>{nextButton}</div>
            )
          ) : (
            nextButton && (
              <div className={cardCss.cardFooter}>
                <SheetActions>{nextButton}</SheetActions>
              </div>
            )
          )
        ) : model.readOnly || refreshFailed ? null : isDeclining ? (
          <ReasonForm
            form={{
              label: t("web.goalStepUp.whyDecline"),
              variant: "optional",
              options: [],
              submit: t("web.requestStepUp.dialog.declineSubmit"),
              cancelLabel: t("web.stepUp.back"),
            }}
            phone={phone}
            actionSize="answer"
            footer={SheetActions}
            focused={{ disabled, focusOnOpen: true }}
            disabled={disabled}
            error={resolveDeclineError(t, card.declineError)}
            onClearError={onClearError}
            send={(reason) => {
              move("settled");
              onDecline(reason || undefined);
            }}
            cancel={() => {
              move("decline");
              onMode("idle");
            }}
          >
            {({ fields, actions }) => (
              <>
                <div className={cardCss.stepFields}>{fields}</div>
                <div className={cardCss.cardFooter}>{actions}</div>
              </>
            )}
          </ReasonForm>
        ) : isPasswordStep ? (
          <div ref={passwordField} className={cardCss.stepFooter}>
            <PasswordStep
              value={card.password}
              onValueChange={onPassword}
              onSubmit={() => {
                move("settled");
                onApprove();
              }}
              onBack={() => {
                move("continue");
                onMode("idle");
              }}
              confirmLabel={t("web.requestStepUp.dialog.approve")}
              loadingLabel={t("web.stepUp.approving")}
              recoveryHref={model.recoveryHref}
              googleHref={model.googleHref}
              frequencyNote={model.frequencyNote}
              error={passwordError}
              disabled={!online}
              loading={card.pending}
            />
          </div>
        ) : (
          (model.canApprove || model.canDecline) && (
            <div className={cardCss.cardFooter}>
              <SheetActions>
                {model.canDecline && (
                  <Button
                    type="button"
                    variant="secondary"
                    size="answer"
                    disabled={disabled}
                    data-decline-action=""
                    onClick={() => {
                      onMode("declining");
                    }}
                  >
                    {t("web.requestStepUp.dialog.decline")}
                  </Button>
                )}
                {model.canApprove && (
                  <ReadFirstButton
                    textKey={readKey}
                    needsRest={hasOverflow && mainBodyRead && !foldedRead}
                    onShowRest={
                      hasOverflow && mainBodyRead && !foldedRead
                        ? () => {
                            setDetailsExpanded(true);
                            requestAnimationFrame(() => {
                              foldedDetailsRef.current?.scrollIntoView({
                                block: "start",
                                behavior: "auto",
                              });
                            });
                          }
                        : undefined
                    }
                    type="button"
                    variant="primary"
                    size="answer"
                    disabled={disabled}
                    loading={card.pending}
                    focusableWhenDisabled
                    data-continue-action=""
                    onClick={() => {
                      if (
                        disabled ||
                        !isTextRead(readKey) ||
                        (hasOverflow && !isTextRead(foldedReadKey))
                      ) {
                        return;
                      }
                      move("settled");
                      onApprove();
                    }}
                  >
                    {t("web.requestStepUp.dialog.approve")}
                  </ReadFirstButton>
                )}
              </SheetActions>
            </div>
          )
        )}
      </div>
    </StepUpShell>
  );
}
