"use client";

import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import { Link } from "@lorebay/ui/link";
import {
  isTextRead,
  ReadFirstButton,
  showRest,
  TextEnd,
} from "@lorebay/ui/read-first";
import { isolateValues } from "@lorebay/ui/ltr-value";
import type { ReasonFieldValue } from "@lorebay/ui/reason-field";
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
import { editedByText } from "../../../../shell/knowledge-credit";
import {
  initialCardState,
  type RuleStepUpCardState,
  type RuleStepUpDecidedChange,
  type RuleStepUpModel,
  type RuleStepUpOpenChange,
  type RuleStepUpSignInNotice,
} from "./rule-step-up-model";
import { ruleStepUpReadKey } from "../read-first-keys";
import { SheetDetails } from "./evidence";
import { Receipt } from "./step-up-view";
import {
  resolveDeclineError,
  SheetActions,
  StepUpShell,
  StepUpRefusal,
  StepUpPassword,
  useOpenerLine,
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
  cards: Readonly<Record<string, RuleStepUpCardState>>;
  navigation: RouteNavigation;
  onRetryOnline?: () => void;
  onReload?: () => void;
  onOpenConfirm: (changeId: string) => void;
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
  cards,
  navigation,
  onRetryOnline,
  onReload,
  onOpenConfirm,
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
  const opener = useOpenerLine(model.opener);
  const openerDetails = opener && <p>{opener}</p>;
  const single = model.changes.length === 1 ? model.changes[0] : undefined;

  /** One open change is named by what approving does to it. */
  function titleFor({ proposal }: RuleStepUpOpenChange) {
    const { before, change } = proposal;
    const act = !before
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
    const name = change.entry?.name ?? before?.name ?? "";
    return t("web.requestStepUp.titleOne", {
      act,
      name: `\u2068${name}\u2069`,
    });
  }
  const title = !single
    ? t("web.requestStepUp.dialog.titleMultiple", {
        count: Math.max(1, model.changes.length),
      })
    : single.kind === "open"
      ? titleFor(single)
      : single.title;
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
      online={online}
      allDecided={allDecided}
      refreshFailed={refreshFailed}
      signInNotice={signInNotice}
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
              {change.edited && actor && <p>{editedByText(t, actor.name)}</p>}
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

        return (
          <section
            key={change.id}
            ref={bindCard(change.id)}
            className={ruleCss.change}
          >
            {heading(change, titleId)}
            <div
              id={evidenceId}
              role="region"
              aria-label={t("web.requestStepUp.dialog.evidenceLabel")}
              aria-labelledby={`${evidenceId} ${single ? headingId : titleId}`}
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
                  sheet={{
                    why: change.rationale && (
                      <figure className={css.claim}>
                        <figcaption>
                          {t("web.requestStepUp.dialog.claim", {
                            name: askerName,
                          })}
                        </figcaption>
                        <blockquote>
                          <q dir="auto">{isolateValues(change.rationale)}</q>
                        </blockquote>
                      </figure>
                    ),
                    details: openerDetails,
                    notice: change.edited ? (
                      <>
                        {t("web.requestStepUp.dialog.heldEditNotice")}
                        {change.editHref && !card.pending && (
                          <>
                            {" "}
                            <Link render={<a href={change.editHref} />}>
                              {t("web.requestStepUp.dialog.changeMyEdits")}
                            </Link>
                          </>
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
            {refreshFailed ? null : !mayAct ? (
              <p className={css.next} data-settled-line="" tabIndex={-1}>
                {t("web.requestStepUp.dialog.readOnly")}
              </p>
            ) : card.mode === "declining" ? (
              <ReasonForm
                form={{
                  label: t("web.requestStepUp.dialog.declineNote"),
                  variant: "optional",
                  options: declineKnowledge(t),
                  submit: t("web.requestStepUp.dialog.declineSubmit"),
                }}
                phone={phone}
                actionSize="page-action"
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
            ) : card.mode === "confirming" && canConfirm ? (
              <form
                className={ruleCss.confirmForm}
                onSubmit={(event) => {
                  event.preventDefault();
                  if (disabled) return;
                  if (!isTextRead(readKey)) {
                    showRest(readKey);
                    return;
                  }
                  pendingFocusRef.current = {
                    changeId: change.id,
                    target: "settled",
                  };
                  onApprove(change);
                }}
              >
                {card.needsPassword && (
                  <StepUpPassword
                    value={card.password}
                    onChange={(value) => {
                      onPasswordChange(change.id, value);
                    }}
                  />
                )}
                <SheetActions>
                  <ReadFirstButton
                    textKey={readKey}
                    type="submit"
                    variant="primary"
                    size="page-action"
                    disabled={disabled}
                    focusableWhenDisabled
                  >
                    {t("web.requestStepUp.dialog.approveRule")}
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
              </form>
            ) : (
              <SheetActions>
                {canConfirm && (
                  <ReadFirstButton
                    textKey={readKey}
                    type="button"
                    variant="primary"
                    size="page-action"
                    disabled={disabled}
                    focusableWhenDisabled
                    data-continue-action=""
                    onClick={() => {
                      if (!isTextRead(readKey)) return;
                      pendingFocusRef.current = {
                        changeId: change.id,
                        target: "confirm",
                      };
                      onOpenConfirm(change.id);
                    }}
                  >
                    {t("web.requestStepUp.dialog.continueToApproval")}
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
        <SheetDetails>{openerDetails}</SheetDetails>
      )}
    </StepUpShell>
  );
}
