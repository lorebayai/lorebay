"use client";

import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import { useFormats } from "@lorebay/ui/format";
import { OutcomeLine, type WriteOutcome } from "@lorebay/ui/outcome-line";
import { useEffect, useRef } from "react";

import type { GoalConfirmation } from "../../../../api/goal-confirmation";
import { ActionDialog, DialogCancel } from "../../../../shell/dialog-parts";
import {
  followRouteLink,
  type RouteNavigation,
} from "../../../../shell/route-navigation";

import { ProofCheck } from "../step-up/evidence";
import css from "./goal-confirmation-view.module.css";

export function GoalConfirmationView({
  preview,
  phone,
  base,
  navigation,
  spaceId,
  pending,
  error,
  outcome,
  handoff,
  onConfirm,
  onClose,
}: {
  preview: GoalConfirmation;
  phone: boolean;
  base: string;
  navigation: RouteNavigation;
  spaceId: string;
  pending: boolean;
  error?: string;
  outcome?: WriteOutcome;
  handoff?: string;
  onConfirm: () => void;
  onClose: () => void;
}) {
  const t = useTranslations();
  const { number } = useFormats();
  const left = preview.checks.filter(
    ({ state }) => state === "claimed_pass",
  ).length;
  const size = phone ? "touch" : "lg";
  const outcomeRef = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (error || outcome)
      outcomeRef.current?.scrollIntoView({ block: "nearest" });
  }, [error, outcome]);
  return (
    <ActionDialog
      title={t("web.requests.goalConfirmation.title")}
      backLabel={t("web.requests.goalConfirmation.backToInbox")}
      phone={phone}
      onClose={onClose}
      actions={
        <>
          <DialogCancel phone={phone} onClick={onClose} />
          {left && handoff ? (
            <Button
              size={size}
              variant="primary"
              render={<a href={handoff} />}
              onClick={(event) => {
                followRouteLink(event, handoff, navigation.onNavigate);
              }}
            >
              {t("web.requests.decisionView.continueToApproval")}
            </Button>
          ) : (
            <Button
              size={size}
              variant="primary"
              disabled={left > 0 || pending}
              loading={pending && !outcome}
              onClick={onConfirm}
            >
              {t("web.requests.decisionView.confirmAchieved")}
            </Button>
          )}
        </>
      }
    >
      {left > 0 && (
        <p role="status">
          {t("web.requests.goalConfirmation.remainingToCheck", {
            count: number(left, { useGrouping: false }),
            countNumber: left,
          })}
        </p>
      )}
      <ol
        aria-label={t("web.requests.decisionView.checksLabel")}
        className={css.checks}
        role="list"
      >
        {preview.checks.map((check) => (
          <ProofCheck
            key={check.key}
            check={check}
            base={base}
            navigation={navigation}
            spaceId={spaceId}
            checked={false}
            mayCheck={false}
            disabled
            words={{
              passed: t("web.requests.goalConfirmation.checkPassed"),
              claimed: t("web.requests.goalConfirmation.checkClaimed"),
              missing: t("web.requests.goalConfirmation.checkMissing"),
              pass: t("web.requests.goalConfirmation.checkPass"),
            }}
            onCheck={() => undefined}
          />
        ))}
      </ol>
      {preview.effects.map((effect, index) => (
        <p key={index}>{effect}</p>
      ))}
      {!!preview.spend.length && (
        <section
          aria-label={t("web.requests.goalConfirmation.reportedSpend")}
          className={css.spend}
        >
          {preview.spend.map((line, index) => (
            <p key={index}>{line}</p>
          ))}
        </section>
      )}
      {(error || outcome) && (
        <OutcomeLine
          ref={outcomeRef}
          className={css.outcome}
          outcome={outcome ?? { kind: "refused", message: error }}
        />
      )}
    </ActionDialog>
  );
}
