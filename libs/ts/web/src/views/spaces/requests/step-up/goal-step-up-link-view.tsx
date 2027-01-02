"use client";

import { useTranslations } from "#translator";
import { AgentMark } from "@lorebay/ui/agent-mark";
import { Button } from "@lorebay/ui/button";
import {
  Disclosure,
  DisclosurePanel,
  DisclosureTrigger,
} from "@lorebay/ui/disclosure";
import { Link } from "@lorebay/ui/link";
import { Meter, MeterIndicator, MeterTrack } from "@lorebay/ui/meter";
import { LargeNumber } from "@lorebay/ui/stat-figure";
import { PasswordStep } from "@lorebay/ui/step-up-gate";
import { ArrowLeft, Check } from "lucide-react";
import {
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { goalTextPlain } from "../../../../api/decision-review";
import type { GoalConfirmation } from "../../../../api/goal-confirmation";
import { basedRouteHref } from "../../../../shell/route-navigation";
import { emptyReason, ReasonForm } from "../waiting-on-you/decision-reason";
import { PersonMark, proofSource } from "./evidence";
import type { GoalStepUpViewProps } from "./goal-step-up-view";
import {
  stepUpCardId,
  type GoalStepUpModel,
  type GoalCheckCredit,
} from "./rule-step-up-model";
import {
  resolveDeclineError,
  SheetActions,
  StepUpRefusal,
  StepUpShell,
  useStepUpCardFocus,
} from "./step-up-shell";
import css from "./goal-step-up-link.module.css";

const detailedCheckLimit = 8;
type Check = GoalConfirmation["checks"][number];
type LinkDetails = NonNullable<GoalStepUpModel["goalLink"]>;

function checkCredits(
  checks: readonly Check[],
  credits: LinkDetails["credits"],
) {
  const groups = new Map<string, { credit?: GoalCheckCredit; count: number }>();
  for (const check of checks) {
    const credit: GoalCheckCredit | undefined =
      check.state === "claimed_pass" ? { kind: "you" } : credits[check.key];
    const key =
      !credit || credit.kind === "you"
        ? (credit?.kind ?? "other")
        : `${credit.kind}:${credit.id}`;
    const group = groups.get(key);
    if (group) group.count++;
    else groups.set(key, { credit, count: 1 });
  }
  return [...groups.values()].sort((a, b) => b.count - a.count);
}

function CheckEvidence({
  check,
  webBase,
  navigation,
  spaceId,
  shownFile,
}: {
  check: Check;
  webBase: string;
  navigation: GoalStepUpViewProps["navigation"];
  spaceId: string;
  shownFile?: string;
}) {
  const t = useTranslations();
  const corroboration =
    "corroboration" in check ? check.corroboration : undefined;
  const evidence = check.evidence.filter(
    ({ url, attached }) => url !== shownFile || attached,
  );
  if (!corroboration && check.evidence.length > 0 && evidence.length === 0)
    return null;

  return (
    <div className={css.evidence}>
      {corroboration && <p dir="auto">{corroboration}</p>}
      {check.evidence.length === 0 && (
        <p>{t("web.goalStepUp.linkMissingEvidence")}</p>
      )}
      {evidence.map(({ label, url, attached }, index) => {
        const shown = url != null && url === shownFile;
        const source = proofSource(webBase, navigation, spaceId, url);
        return (
          <div key={index}>
            {shown ? null : source ? (
              <Link href={source.href} target="_blank" rel="noreferrer">
                {label}
              </Link>
            ) : (
              <bdi>{label}</bdi>
            )}
            {attached && <p dir="auto">{attached}</p>}
          </div>
        );
      })}
    </div>
  );
}

type CheckEvidenceContext = Omit<Parameters<typeof CheckEvidence>[0], "check">;

function CheckSummary({
  checks,
  credits,
  grouped,
}: {
  checks: readonly Check[];
  credits: LinkDetails["credits"];
  grouped: boolean;
}) {
  const t = useTranslations();
  if (!grouped)
    return (
      <ul className={css.checkList}>
        {checks.map((check) => (
          <li key={check.key}>
            <Check className={css.checkMark} aria-hidden="true" />
            <bdi>{goalTextPlain(check.wording)}</bdi>
          </li>
        ))}
      </ul>
    );
  return (
    <ul className={css.creditList}>
      {checkCredits(checks, credits).map(({ credit, count }) => (
        <li
          key={
            credit && credit.kind !== "you"
              ? `${credit.kind}:${credit.id}`
              : (credit?.kind ?? "other")
          }
        >
          <strong>{t("web.goalStepUp.linkCreditCount", { count })}</strong>
          {credit?.kind === "verifier"
            ? t("web.goalStepUp.linkCheckedBy", { name: credit.name })
            : credit?.kind === "proof"
              ? t("web.goalStepUp.linkProvedBy", { name: credit.name })
              : credit?.kind === "you"
                ? t("web.goalStepUp.linkCheckedByYou")
                : t("web.goalStepUp.linkOtherChecks")}
        </li>
      ))}
    </ul>
  );
}

function GoalReviewDetails({
  preview,
  passed,
  phone,
  password,
  credits,
  spend,
  href,
  open,
  onOpenChange,
  evidence,
}: {
  preview: GoalConfirmation;
  passed: number;
  phone: boolean;
  password: boolean;
  credits: LinkDetails["credits"];
  spend: readonly string[];
  href?: string;
  open: boolean;
  onOpenChange: (open: boolean) => void;
  evidence: CheckEvidenceContext;
}) {
  const t = useTranslations();
  const panelId = useId();
  const countButton = useRef<HTMLButtonElement>(null);
  const detailsButton = useRef<HTMLButtonElement>(null);
  const { checks } = preview;
  const total = checks.length;
  const count = { passed, total };
  const grouped = total > detailedCheckLimit;
  const expandableCount = password || (!grouped && (phone || open));
  const number = t("web.goalStepUp.linkCheckNumber", count);
  const noun = t(
    grouped && !password
      ? "web.goalStepUp.linkChecks"
      : "web.goalStepUp.linkChecksPassed",
    { total },
  );
  const cancellations =
    preview.decision_effects
      ?.filter(({ kind }) => kind === "cancel")
      .map(({ words }) => words) ?? preview.effects;
  const effects =
    open && !password
      ? [
          ...cancellations,
          ...(preview.decision_effects
            ?.filter(({ kind }) => kind === "other")
            .map(({ words }) => words) ?? []),
          ...spend,
        ]
      : cancellations;

  return (
    <Disclosure
      className={css.reviewDetails}
      open={open}
      onOpenChange={(next) => {
        if (
          !next &&
          !password &&
          !phone &&
          document.activeElement === countButton.current
        )
          detailsButton.current?.focus();
        onOpenChange(next);
      }}
    >
      {expandableCount ? (
        <DisclosureTrigger
          ref={countButton}
          variant="detail"
          className={css.countTrigger}
          aria-controls={panelId}
        >
          <span className={css.countNumber}>{number}</span>{" "}
          <span className={css.countLabel}>{noun}</span>
        </DisclosureTrigger>
      ) : (
        <LargeNumber
          value={number}
          noun={<span className={css.countLabel}>{noun}</span>}
        />
      )}
      <Meter
        max={total}
        value={passed}
        aria-label={t("web.goalStepUp.linkProgress", count)}
      >
        <MeterTrack>
          <MeterIndicator />
        </MeterTrack>
      </Meter>
      {!open && !password && (grouped || !phone) && (
        <CheckSummary checks={checks} credits={credits} grouped={grouped} />
      )}
      {effects.length > 0 && (
        <div>
          {effects.map((words) => (
            <p key={words} className={css.effect} dir="auto">
              {words}
            </p>
          ))}
        </div>
      )}
      {!password && (
        <div className={css.detailsActions}>
          <DisclosureTrigger
            ref={detailsButton}
            variant="detail"
            className={css.detailsTrigger}
            aria-controls={panelId}
          >
            {t(
              open
                ? "web.goalStepUp.linkHideDetails"
                : "web.goalStepUp.linkSeeDetails",
            )}
          </DisclosureTrigger>
          {open && href && (
            <Link variant="place" href={href}>
              {t("web.goalStepUp.linkSeeTheGoal")}
            </Link>
          )}
        </div>
      )}
      <DisclosurePanel id={panelId} keepMounted>
        <ul className={css.detailChecks}>
          {checks.map((check) => (
            <li key={check.key}>
              <strong dir="auto">{goalTextPlain(check.wording)}</strong>
              <CheckEvidence check={check} {...evidence} />
            </li>
          ))}
        </ul>
      </DisclosurePanel>
    </Disclosure>
  );
}

export function GoalLinkQuestion({
  model,
  link,
  webBase,
  navigation,
  phone,
  online,
  refreshFailed,
  signInNotice,
  decisionStatus,
  card,
  passes,
  onPasses,
  onConfirm,
  onNotYet,
  onMode,
  onPassword,
  onClearError,
  onRenewEvidence,
  onRetryOnline,
  onReload,
}: GoalStepUpViewProps & { link: LinkDetails }) {
  const t = useTranslations();
  const preview = model.preview;
  const cardId = stepUpCardId(model);
  const { bindCard, pendingFocusRef } = useStepUpCardFocus(
    [{ id: cardId, kind: preview ? "open" : "decided" }],
    { [cardId]: card },
  );
  const heading = useRef<HTMLHeadingElement>(null);
  const continueButton = useRef<HTMLButtonElement>(null);
  const [reason, setReason] = useState(emptyReason);
  const [detailsMode, setDetailsMode] = useState<"review" | "password" | null>(
    null,
  );
  const mode = card.needsPassword ? "password" : "review";
  const detailsOpen = detailsMode === mode;
  const showOwner = detailsOpen && mode === "review";
  const claims =
    preview?.checks.filter(({ state }) => state === "claimed_pass") ?? [];
  const nextClaim = claims.findIndex(({ key }) => !passes.has(key));
  const claim = claims[nextClaim];
  const previous = claims[(claim ? nextClaim : claims.length) - 1];
  const passed =
    preview?.checks.filter(
      ({ state, key }) => state === "passed" || passes.has(key),
    ).length ?? 0;
  const declining = card.mode === "declining";
  const passwordStep = Boolean(
    preview && !refreshFailed && !declining && card.needsPassword && !claim,
  );
  const disabled = !online || card.pending;
  const readyAfterSignIn =
    card.mode === "confirming" &&
    !card.needsPassword &&
    !claim &&
    !card.refusal;
  useEffect(() => {
    if (readyAfterSignIn) continueButton.current?.focus();
  }, [readyAfterSignIn]);
  const receipt = link.receipt;
  const closed = !preview && !receipt;
  const asker =
    claim && !declining
      ? link.claimants[claim.key]
      : (link.confirmedPursuer ?? model.asker);
  const askerName = asker?.name ?? claim?.source ?? model.asker.name;
  const agent = asker?.kind === "agent";
  const receiptCaption =
    receipt && agent
      ? t(
          receipt.kind === "confirmed"
            ? "web.goalStepUp.linkLedGoal"
            : "web.goalStepUp.linkAsksAgain",
        )
      : undefined;
  const file = claim && !declining ? link.fileEvidence[claim.key] : undefined;
  const fileSource =
    file && proofSource(webBase, navigation, model.spaceId, file.href);
  const still = fileSource ? file.still : undefined;
  const passwordRefusal =
    card.needsPassword &&
    !claim &&
    !declining &&
    (card.refusal?.code === "sign_in.locked" ||
      card.refusal?.code === "step_up.password_mismatch")
      ? card.refusal
      : undefined;
  const passwordError = passwordRefusal?.retryAtLabel
    ? t("web.stepUp.lockedRetryAt", { time: passwordRefusal.retryAtLabel })
    : resolveDeclineError(t, passwordRefusal);
  const passwordField = useRef<HTMLDivElement>(null);
  const passwordEvidenceOpen = passwordStep && detailsOpen;
  useLayoutEffect(() => {
    const footer = passwordField.current;
    const content = footer?.parentElement;
    if (!passwordEvidenceOpen || !footer || !content) return;

    const measure = () => {
      content.style.setProperty(
        "--password-evidence-footer-height",
        `${String(footer.getBoundingClientRect().height)}px`,
      );
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(footer, { box: "border-box" });
    return () => {
      observer.disconnect();
      content.style.removeProperty("--password-evidence-footer-height");
    };
  }, [passwordEvidenceOpen]);
  useEffect(() => {
    if (passwordRefusal) passwordField.current?.querySelector("input")?.focus();
  }, [passwordRefusal]);
  const evidenceProps = { webBase, navigation, spaceId: model.spaceId };
  const backHref =
    model.inboxHref ?? model.target.href ?? basedRouteHref(webBase, "start");
  const title =
    receipt?.kind === "confirmed"
      ? t("web.goalStepUp.linkConfirmed", { goal: model.target.title })
      : receipt?.kind === "notYet"
        ? t("web.goalStepUp.linkReasonQuote", { reason: model.reason ?? "" })
        : !preview
          ? model.target.title
          : declining
            ? t("web.goalStepUp.linkMissing")
            : claim
              ? goalTextPlain(claim.wording)
              : t("web.goalStepUp.linkGoalTitle", { goal: model.target.title });
  const ownerLine = showOwner
    ? t("web.goalStepUp.linkForOwner", { name: link.ownerName })
    : undefined;
  const askerLine = closed
    ? undefined
    : receipt
      ? agent &&
        t(
          receipt.kind === "confirmed"
            ? "web.goalStepUp.linkFreeAgain"
            : "web.goalStepUp.linkWorksOnIt",
          { name: askerName },
        )
      : declining
        ? agent && t("web.goalStepUp.linkTell", { name: askerName })
        : claim
          ? t("web.goalStepUp.linkClaimed", { name: claim.source })
          : agent
            ? t("web.goalStepUp.linkSaysReached", { name: askerName })
            : (ownerLine ?? model.target.space);

  function focusNextHeading() {
    requestAnimationFrame(() => heading.current?.focus());
  }

  function confirm() {
    pendingFocusRef.current = { changeId: cardId, target: "settled" };
    onConfirm();
  }

  let actions: ReactNode;
  if (!preview && model.target.href) {
    actions = (
      <SheetActions>
        <Button
          variant="primary"
          size="answer"
          render={<a href={model.target.href} />}
        >
          {t("web.goalStepUp.linkSeeGoal")}
        </Button>
      </SheetActions>
    );
  } else if (preview && !refreshFailed) {
    if (declining) {
      actions = (
        <ReasonForm
          form={{
            label: t("web.goalStepUp.linkMissing"),
            variant: "required",
            options: [],
            submit: t("web.goalStepUp.linkSend"),
            cancelLabel: t("web.stepUp.back"),
          }}
          phone={phone}
          actionSize="answer"
          footer={SheetActions}
          focused={{ disabled, hideLabel: true, backFirst: !phone }}
          draft={{ value: reason, onValueChange: setReason, focus: true }}
          disabled={disabled}
          error={resolveDeclineError(t, card.declineError)}
          onClearError={onClearError}
          send={onNotYet}
          cancel={() => {
            setReason(emptyReason);
            onMode("idle");
            focusNextHeading();
          }}
        />
      );
    } else if (passwordStep) {
      actions = (
        <PasswordStep
          value={card.password}
          onValueChange={onPassword}
          onSubmit={confirm}
          onBack={() => {
            onMode("idle");
            focusNextHeading();
          }}
          confirmLabel={t("web.goalStepUp.confirmAchieved")}
          blockedLabel={t("web.goalStepUp.confirmAchieved")}
          loadingLabel={t("web.goalStepUp.linkConfirming")}
          recoveryHref={link.recoveryHref}
          error={passwordError}
          disabled={disabled}
          loading={card.pending}
        />
      );
    } else {
      const confirmButton = (
        <Button
          ref={continueButton}
          variant="primary"
          size="answer"
          disabled={disabled}
          data-continue-action=""
          onClick={
            claim
              ? () => {
                  onPasses(claim.key, true);
                  focusNextHeading();
                }
              : confirm
          }
        >
          {t(
            claim
              ? "web.goalStepUp.linkYesReady"
              : "web.goalStepUp.confirmAchieved",
          )}
        </Button>
      );
      const notYet = (
        <Button
          variant="secondary"
          size="answer"
          disabled={disabled}
          data-decline-action=""
          onClick={() => {
            onMode("declining");
          }}
        >
          {t("web.goalStepUp.notYet")}
        </Button>
      );
      actions = (
        <SheetActions>
          {phone ? confirmButton : notYet}
          {phone ? notYet : confirmButton}
        </SheetActions>
      );
    }
  }

  return (
    <StepUpShell
      model={model}
      kind="goal"
      title={title}
      online={online}
      allDecided={!preview}
      refreshFailed={refreshFailed}
      signInNotice={signInNotice}
      decisionStatus={closed ? undefined : decisionStatus}
      navigation={navigation}
      onRetryOnline={onRetryOnline}
      frame={{
        className: [css.page, still && css.withFile].filter(Boolean).join(" "),
        heading,
        showWordmark: false,
        beforeCard:
          file && still && fileSource ? (
            <ClaimFileStill
              key={still.src}
              href={fileSource.href}
              name={file.name}
              src={still.src}
              token={still.token}
              onRenew={onRenewEvidence}
            />
          ) : undefined,
        back:
          previous && !declining && !card.needsPassword && !disabled ? (
            <Button
              variant="ghost"
              size="page-action"
              leadingIcon={ArrowLeft}
              onClick={() => {
                onPasses(previous.key, false);
                focusNextHeading();
              }}
            >
              {t("web.stepUp.back")}
            </Button>
          ) : (
            backHref && (
              <Button
                variant="ghost"
                size="page-action"
                leadingIcon={ArrowLeft}
                render={<a href={backHref} />}
              >
                {t("web.stepUp.back")}
              </Button>
            )
          ),
        who: (
          <>
            {askerLine && (
              <div className={css.asker}>
                {agent ? (
                  <AgentMark
                    name={asker.name}
                    harness={asker.harness}
                    size="compact"
                    badge="corner"
                    hideName
                    nested
                  />
                ) : claim && asker ? (
                  <PersonMark person={asker} />
                ) : null}
                <div>
                  <strong dir="auto">{askerLine}</strong>
                  {receiptCaption ? (
                    <span>{receiptCaption}</span>
                  ) : preview && claim && !declining ? (
                    <span>
                      {t("web.goalStepUp.linkProgress", {
                        passed,
                        total: preview.checks.length,
                      })}
                    </span>
                  ) : (
                    !receipt &&
                    !declining &&
                    agent &&
                    (ownerLine ? (
                      <span>{ownerLine}</span>
                    ) : (
                      <bdi>{model.target.space}</bdi>
                    ))
                  )}
                </div>
              </div>
            )}
            {preview && claim && !declining && (
              <p className={css.lead}>
                {t("web.goalStepUp.linkCheckFirst", {
                  current: nextClaim + 1,
                  count: claims.length,
                  goal: model.target.title,
                })}
              </p>
            )}
          </>
        ),
      }}
    >
      <div ref={bindCard(cardId)} className={css.content}>
        {receipt?.kind === "confirmed" && (
          <div className={css.receipt} role="status" tabIndex={-1}>
            <span>{t("web.goalStepUp.linkYouConfirmed")}</span>
            {model.decidedAt && (
              <time dateTime={model.decidedAt}>{model.time}</time>
            )}
          </div>
        )}
        {receipt?.kind === "notYet" && (
          <p className={css.notYetDate} role="status" tabIndex={-1}>
            {receipt.date
              ? t("web.goalStepUp.linkYouDate", { date: receipt.date })
              : t("web.goalStepUp.linkYouToday")}
          </p>
        )}
        {preview &&
          !declining &&
          (claim ? (
            <CheckEvidence
              check={claim}
              {...evidenceProps}
              shownFile={still ? file?.href : undefined}
            />
          ) : (
            <GoalReviewDetails
              preview={preview}
              passed={passed}
              phone={phone}
              password={card.needsPassword}
              credits={link.credits}
              spend={link.spendDetails}
              href={model.target.href}
              open={detailsOpen}
              onOpenChange={(open) => {
                setDetailsMode(open ? mode : null);
              }}
              evidence={evidenceProps}
            />
          ))}
        {closed && (
          <p className={css.closedReason} role="status" tabIndex={-1}>
            {t(
              link.checkNoLongerPasses
                ? "web.goalStepUp.linkCheckNoLongerPasses"
                : "web.goalStepUp.linkReviewEnded",
            )}
          </p>
        )}
        {!closed && (
          <StepUpRefusal
            refusal={passwordRefusal ? undefined : card.refusal}
            onReload={onReload}
            request={false}
          />
        )}
        <div
          ref={passwordField}
          className={css.actions}
          data-password-evidence={passwordEvidenceOpen ? "" : undefined}
        >
          {actions}
        </div>
      </div>
    </StepUpShell>
  );
}

function ClaimFileStill({
  href,
  name,
  src,
  token,
  onRenew,
}: {
  href: string;
  name: string;
  src: string;
  token?: string;
  onRenew?: GoalStepUpViewProps["onRenewEvidence"];
}) {
  const [phase, setPhase] = useState<
    "initial" | "renewing" | "retrying" | "fallback"
  >("initial");
  const renewal = useRef<AbortController>(null);
  useEffect(() => () => renewal.current?.abort(), []);

  async function loadAgain() {
    if (phase !== "initial" || !token || !onRenew) {
      setPhase("fallback");
      return;
    }
    if (renewal.current) return;
    const controller = new AbortController();
    renewal.current = controller;
    setPhase("renewing");
    const result = await onRenew(token, controller.signal).catch(() => "fault");
    if (!controller.signal.aborted)
      setPhase(result === "renewed" ? "retrying" : "fallback");
  }

  return (
    <a
      className={css.filePreview}
      href={href}
      target="_blank"
      rel="noreferrer"
      aria-label={name}
    >
      {phase === "renewing" || phase === "fallback" ? (
        <span>{name}</span>
      ) : (
        <img
          key={phase}
          className={css.fileStill}
          src={src}
          alt=""
          onError={() => {
            void loadAgain();
          }}
        />
      )}
    </a>
  );
}
