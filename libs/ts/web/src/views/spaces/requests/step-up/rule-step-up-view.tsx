"use client";

import { OutcomeLine, type WriteOutcome } from "@lorebay/ui/outcome-line";
import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import { FactList } from "@lorebay/ui/fact-list";
import {
  isTextRead,
  ReadFirstButton,
  showRest,
  TextEnd,
} from "@lorebay/ui/read-first";
import { Link } from "@lorebay/ui/link";
import { isolateValues, LtrValue } from "@lorebay/ui/ltr-value";
import type { ReasonFieldValue } from "@lorebay/ui/reason-field";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import { useId } from "react";

import { FrameWebBase } from "../../../../shell/app-frame";
import type { RouteNavigation } from "../../../../shell/route-navigation";
import { initials } from "../../../people/members/model";
import { channelWords } from "../goal-outcome";
import {
  declineKnowledge,
  ReasonForm,
} from "../waiting-on-you/decision-reason";
import { KnowledgeProposal } from "../waiting-on-you/review-evidence";
import { sheetDetailLabels } from "../../knowledge/review/change-to-decide";
import {
  initialCardState,
  type RuleStepUpCardState,
  type RuleStepUpDecidedChange,
  type RuleStepUpModel,
  type RuleStepUpOpenChange,
  type RuleStepUpSignInNotice,
} from "./rule-step-up-model";
import { ruleStepUpReadKey } from "../read-first-keys";
import { SheetDetails, TargetLink } from "./evidence";
import { Receipt } from "./step-up-view";
import {
  resolveDeclineError,
  SheetActions,
  StepUpShell,
  StepUpRefusal,
  StepUpConfirmationForm,
  useRequestFactRows,
  useStepUpCardFocus,
} from "./step-up-shell";
import css from "./step-up.module.css";
import ruleCss from "./rule-step-up.module.css";

export type RuleStepUpViewProps = {
  model: RuleStepUpModel;
  webBase: string;
  phone: boolean;
  online: boolean;
  refreshFailed?: boolean;
  signInNotice?: RuleStepUpSignInNotice;
  decisionStatus?: WriteOutcome;
  decisionChange?: string;
  cards: Readonly<Record<string, RuleStepUpCardState>>;
  navigation: RouteNavigation;
  onRetryOnline?: () => void;
  onReload?: () => void;
  onCloseConfirm: (changeId: string) => void;
  onPasswordChange: (changeId: string, password: string) => void;
  onApprove: (change: RuleStepUpOpenChange) => void;
  onOpenDecline: (changeId: string) => void;
  onCloseDecline: (changeId: string) => void;
  onClearDeclineError: (changeId: string) => void;
  onDecline: (
    change: RuleStepUpOpenChange,
    reason: string,
    value: ReasonFieldValue,
  ) => void;
  onDismiss: (change: RuleStepUpOpenChange) => void;
};

export function RuleStepUpView({
  model,
  webBase,
  phone,
  online,
  refreshFailed = false,
  signInNotice,
  decisionStatus,
  decisionChange,
  cards,
  navigation,
  onRetryOnline,
  onReload,
  onCloseConfirm,
  onPasswordChange,
  onApprove,
  onOpenDecline,
  onCloseDecline,
  onClearDeclineError,
  onDecline,
  onDismiss,
}: RuleStepUpViewProps) {
  const t = useTranslations();
  const idBase = useId();
  const { bindCard, pendingFocusRef } = useStepUpCardFocus(
    model.changes,
    cards,
  );

  const allDecided =
    model.changes.length > 0 &&
    model.changes.every(
      (change) => change.kind === "decided" || change.kind === "not_rule",
    );
  const askerName = model.asker.name;
  const headingId = `${idBase}-heading`;
  const sharedRows = useRequestFactRows(model.opener, model.hears);
  const openActions =
    model.status === "pending"
      ? model.changes.filter(
          (change): change is RuleStepUpOpenChange =>
            change.kind === "open" && (change.canApprove || change.canDecline),
        )
      : [];
  const activeFormIds = openActions
    .filter((change) => {
      const card = cards[change.id] ?? initialCardState;
      return (
        card.mode === "declining" ||
        (card.mode === "confirming" && change.canApprove && !change.outdated)
      );
    })
    .map((change) => change.id);
  const eligibleCount = openActions.filter(
    (change) => change.canApprove && !change.outdated,
  ).length;
  const solePrimaryFormId =
    activeFormIds.length === 1 ? activeFormIds[0] : undefined;
  const requestFacts = [
    ...(model.age
      ? [
          {
            id: "asked",
            label: t("web.stepUp.asked"),
            value: <bdi>{model.age}</bdi>,
          },
        ]
      : []),
    {
      id: "request",
      label: t("web.stepUp.request"),
      value: (
        <>
          <TargetLink
            target={model.target}
            showKey={false}
            navigation={navigation}
          />
          {model.requestKey && (
            <>
              {" · "}
              <LtrValue>{model.requestKey}</LtrValue>
            </>
          )}
        </>
      ),
    },
    ...sharedRows,
  ];
  const openerDetails = <FactList variant="sheet" facts={requestFacts} />;
  const single = model.changes.length === 1 ? model.changes[0] : undefined;

  function actFor({ proposal }: RuleStepUpOpenChange) {
    const { before, change } = proposal;
    return !before
      ? "new"
      : !change.entry
        ? "removal"
        : before.rule
          ? change.entry.rule
            ? "change"
            : "stops"
          : change.entry.rule
            ? "becomes"
            : "edit";
  }

  function questionFor(change: RuleStepUpOpenChange) {
    return t("web.requestStepUp.question", { act: actFor(change) });
  }

  function followsFor(change: RuleStepUpOpenChange) {
    return t.rich("web.requestStepUp.follows", {
      act: actFor(change),
      textChanged: change.proposal.change.text_changed ? "yes" : "no",
      space: () => <bdi>{model.target.space}</bdi>,
    });
  }

  const title = !single
    ? t("web.requestStepUp.dialog.titleMultiple", {
        count: Math.max(1, model.changes.length),
      })
    : single.kind === "open"
      ? questionFor(single)
      : single.title;
  const subtitle = single?.kind === "open" ? followsFor(single) : undefined;
  const heading = (change: { title: string }, id?: string) =>
    !single && (
      <h2 id={id} className={ruleCss.changeTitle} dir="auto">
        {isolateValues(change.title)}
      </h2>
    );

  function receiptTitle(status: RuleStepUpDecidedChange["status"]) {
    switch (status) {
      case "approved":
      case "resolved":
        return t("web.requestStepUp.dialog.decidedApproved");
      case "rejected":
        return t("web.requestStepUp.dialog.decidedRejected");
      case "dismissed":
        return t("web.requestStepUp.dialog.decidedDismissed");
      case "withdrawn":
        return t("web.requestStepUp.dialog.decidedWithdrawn");
      case "stale":
        return t("web.stepUp.decidedStale");
    }
  }

  return (
    <StepUpShell
      model={model}
      title={title}
      headingId={headingId}
      subtitle={subtitle}
      online={online}
      allDecided={allDecided}
      refreshFailed={refreshFailed}
      signInNotice={signInNotice}
      decisionStatus={decisionChange ? undefined : decisionStatus}
      navigation={navigation}
      onRetryOnline={onRetryOnline}
    >
      {model.changes.map((change) => {
        const card = cards[change.id] ?? initialCardState;
        if (change.kind === "decided") {
          const actor = change.decidedBy
            ? {
                name: change.decidedBy,
                initials: initials(change.decidedBy),
              }
            : undefined;
          return (
            <section
              key={change.id}
              ref={bindCard(change.id)}
              className={ruleCss.change}
            >
              {heading(change)}
              <Receipt
                live
                tone={
                  change.status === "approved" || change.status === "resolved"
                    ? "success"
                    : "info"
                }
                receipt={{
                  title: receiptTitle(change.status),
                  actor,
                  channel:
                    actor &&
                    (change.channel !== undefined ||
                      change.channel_code !== undefined)
                      ? channelWords(t, change)
                      : undefined,
                  time: change.time,
                  dateTime: change.decidedAt ?? undefined,
                }}
              />
            </section>
          );
        }

        if (change.kind === "not_rule") {
          return (
            <section
              key={change.id}
              ref={bindCard(change.id)}
              className={ruleCss.change}
            >
              {heading(change)}
              <p className={css.next} data-settled-line="" tabIndex={-1}>
                {t("web.requestStepUp.dialog.notRule")}
              </p>
            </section>
          );
        }

        if (change.kind === "unlisted_open") {
          return (
            <section
              key={change.id}
              ref={bindCard(change.id)}
              className={ruleCss.change}
            >
              {heading(change)}
              {!refreshFailed && (
                <p className={css.next} data-settled-line="" tabIndex={-1}>
                  {t("web.requestStepUp.dialog.readOnly")}
                </p>
              )}
            </section>
          );
        }

        const titleId = `${idBase}-title-${change.id}`;
        const evidenceId = `${idBase}-evidence-${change.id}`;
        const refusal = card.refusal;
        const mayAct =
          model.status === "pending" &&
          (change.canApprove || change.canDecline);
        const canConfirm = change.canApprove && !change.outdated;
        const disabled = !online || card.pending;
        const readKey = ruleStepUpReadKey(
          model.spaceId,
          model.requestId,
          change,
        );
        const ruleName =
          change.proposal.change.entry?.name ??
          change.proposal.before?.name ??
          change.title;
        const question = questionFor(change);
        const groupLabel = t("web.requestStepUp.dialog.groupLabel", {
          question,
          name: `\u2068${ruleName}\u2069`,
        });
        const SubHeading = single ? "h2" : "h3";

        return (
          <section
            key={change.id}
            ref={bindCard(change.id)}
            className={ruleCss.change}
            role="group"
            aria-label={groupLabel}
          >
            {!single && (
              <div className={ruleCss.batchHead}>
                <h2 id={titleId} className={ruleCss.changeTitle} dir="auto">
                  {question}
                </h2>
                <p className={ruleCss.batchFollows}>{followsFor(change)}</p>
              </div>
            )}
            <div
              id={evidenceId}
              role="region"
              aria-label={
                single
                  ? t("web.requestStepUp.dialog.evidenceLabel")
                  : `${t("web.requestStepUp.dialog.evidenceLabel")}: ${ruleName}`
              }
            >
              <FrameWebBase.Provider value={webBase}>
                <KnowledgeProposal
                  proposal={change.proposal}
                  entries={model.knowledgeEntries}
                  spaceName={model.target.space}
                  phone={phone}
                  headingLevel={single ? 2 : 3}
                  canDecline={change.canDecline && !change.isReversal}
                  around={{
                    named: true,
                    why: change.rationale ?? undefined,
                  }}
                  ruleSheet={{
                    eligible: canConfirm,
                    listed: true,
                    hideMeta: card.mode === "confirming" && card.needsPassword,
                  }}
                  sheet={{
                    why: change.rationale && (
                      <figure className={css.claim}>
                        <figcaption>
                          <span aria-hidden="true">{askerName}: </span>
                          <VisuallyHidden>
                            {t("web.requestStepUp.dialog.claim", {
                              name: askerName,
                            })}
                          </VisuallyHidden>
                        </figcaption>
                        <blockquote>
                          <q dir="auto">{isolateValues(change.rationale)}</q>
                        </blockquote>
                      </figure>
                    ),
                    detailRows: requestFacts,
                    notice: change.edited ? (
                      <>
                        {t("web.requestStepUp.dialog.heldEditNotice")}{" "}
                        {change.editHref && (
                          <Link variant="prose" href={change.editHref}>
                            {t("web.requestStepUp.dialog.changeMyEdits")}
                          </Link>
                        )}
                      </>
                    ) : undefined,
                  }}
                  navigation={navigation}
                  spaceId={model.spaceId}
                />
              </FrameWebBase.Provider>
              <TextEnd textKey={readKey} />
            </div>
            <StepUpRefusal refusal={refusal} onReload={onReload} />
            {decisionChange === change.id && (
              <OutcomeLine outcome={decisionStatus} />
            )}
            {refreshFailed ? null : !mayAct ? (
              <p className={css.next} data-settled-line="" tabIndex={-1}>
                {t("web.requestStepUp.dialog.readOnly")}
              </p>
            ) : card.mode === "declining" ? (
              <div className={ruleCss.confirmForm}>
                <SubHeading className={ruleCss.confirmTitle}>
                  {t("web.requestStepUp.dialog.declineTitle")}
                </SubHeading>
                <ReasonForm
                  form={{
                    label: t("web.requestStepUp.dialog.declineNote", {
                      name: askerName,
                    }),
                    variant: "optional",
                    options: declineKnowledge(t),
                    submit: t("web.requestStepUp.dialog.declineSubmit"),
                  }}
                  phone={phone}
                  actionSize="page-action"
                  submitVariant={
                    solePrimaryFormId === change.id ? "primary" : "secondary"
                  }
                  footer={SheetActions}
                  focused={{ disabled }}
                  disabled={disabled}
                  error={resolveDeclineError(t, card.declineError)}
                  onClearError={() => {
                    onClearDeclineError(change.id);
                  }}
                  send={(reason, value) => {
                    pendingFocusRef.current = {
                      changeId: change.id,
                      target: "settled",
                    };
                    onDecline(change, reason, value);
                  }}
                  cancel={() => {
                    pendingFocusRef.current = {
                      changeId: change.id,
                      target: "decline",
                    };
                    onCloseDecline(change.id);
                  }}
                />
              </div>
            ) : card.mode === "confirming" && canConfirm ? (
              <StepUpConfirmationForm
                className={ruleCss.confirmForm}
                password={
                  card.needsPassword
                    ? {
                        value: card.password,
                        label: t("web.requestStepUp.dialog.yourPassword"),
                        onChange: (value) => {
                          onPasswordChange(change.id, value);
                        },
                      }
                    : undefined
                }
                canConfirm={() => {
                  if (disabled) return false;
                  if (!isTextRead(readKey)) {
                    showRest(readKey);
                    return false;
                  }
                  return true;
                }}
                onConfirm={() => {
                  pendingFocusRef.current = {
                    changeId: change.id,
                    target: "settled",
                  };
                  onApprove(change);
                }}
              >
                <SheetActions>
                  <ReadFirstButton
                    textKey={readKey}
                    type="submit"
                    variant={
                      solePrimaryFormId === change.id ? "primary" : "secondary"
                    }
                    size="page-action"
                    loading={card.pending}
                    disabled={disabled}
                    focusableWhenDisabled
                  >
                    {t("web.requestStepUp.dialog.approve")}
                  </ReadFirstButton>
                  <Button
                    type="button"
                    variant="secondary"
                    size="page-action"
                    disabled={card.pending}
                    onClick={() => {
                      pendingFocusRef.current = {
                        changeId: change.id,
                        target: "continue",
                      };
                      onCloseConfirm(change.id);
                    }}
                  >
                    {t("web.stepUp.back")}
                  </Button>
                </SheetActions>
              </StepUpConfirmationForm>
            ) : (
              <SheetActions>
                {canConfirm && (
                  <ReadFirstButton
                    textKey={readKey}
                    type="button"
                    variant={
                      activeFormIds.length === 0 && eligibleCount === 1
                        ? "primary"
                        : "secondary"
                    }
                    size="page-action"
                    loading={card.pending}
                    disabled={disabled}
                    focusableWhenDisabled
                    data-dialog-submit=""
                    data-continue-action=""
                    onClick={() => {
                      if (disabled || !isTextRead(readKey)) return;
                      pendingFocusRef.current = {
                        changeId: change.id,
                        target: "settled",
                      };
                      onApprove(change);
                    }}
                  >
                    {t("web.requestStepUp.dialog.approve")}
                  </ReadFirstButton>
                )}
                {change.canDecline && (
                  <Button
                    type="button"
                    variant="secondary"
                    size="page-action"
                    disabled={disabled}
                    focusableWhenDisabled
                    data-decline-action=""
                    onClick={() => {
                      if (disabled) return;
                      if (change.isReversal) {
                        pendingFocusRef.current = {
                          changeId: change.id,
                          target: "settled",
                        };
                        onDismiss(change);
                      } else onOpenDecline(change.id);
                    }}
                  >
                    {change.isReversal
                      ? t("web.requestStepUp.dialog.dismiss")
                      : t("web.requestStepUp.dialog.decline")}
                  </Button>
                )}
              </SheetActions>
            )}
          </section>
        );
      })}
      {!model.changes.some(({ kind }) => kind === "open") && (
        <SheetDetails
          phone={phone}
          label={sheetDetailLabels(t).seeDetails}
          phoneLabel={sheetDetailLabels(t).whyAndDetails}
          backLabel={t("web.stepUp.back")}
        >
          {openerDetails}
        </SheetDetails>
      )}
    </StepUpShell>
  );
}
