"use client";

import { Button } from "@lorebay/ui/button";
import { OutcomeLine } from "@lorebay/ui/outcome-line";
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
  retry,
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
  retry?: () => void;
  handoff?: string;
  onConfirm: () => void;
  onClose: () => void;
}) {
  const left = preview.checks.filter(
    ({ state }) => state === "claimed_pass",
  ).length;
  const size = phone ? "touch" : "lg";
  const outcome = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (error) outcome.current?.scrollIntoView({ block: "nearest" });
  }, [error]);
  return (
    <ActionDialog
      title="Confirm achieved"
      backLabel="Back to Inbox"
      phone={phone}
      onClose={onClose}
      actions={
        <>
          <DialogCancel phone={phone} onClick={onClose} />
          {retry ? (
            <Button
              size={size}
              variant="primary"
              onClick={retry}
              loading={pending}
            >
              Try again
            </Button>
          ) : left && handoff ? (
            <Button
              size={size}
              variant="primary"
              render={<a href={handoff} />}
              onClick={(event) => {
                followRouteLink(event, handoff, navigation.onNavigate);
              }}
            >
              Continue to approval
            </Button>
          ) : (
            <Button
              size={size}
              variant="primary"
              disabled={left > 0}
              loading={pending}
              onClick={onConfirm}
            >
              Confirm achieved
            </Button>
          )}
        </>
      }
    >
      {left > 0 && <p role="status">{left} to check</p>}
      <ol aria-label="Checks" className={css.checks} role="list">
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
            onCheck={() => undefined}
          />
        ))}
      </ol>
      {preview.effects.map((effect, index) => (
        <p key={index}>{effect}</p>
      ))}
      {!!preview.spend.length && (
        <section aria-label="Reported spend" className={css.spend}>
          {preview.spend.map((line, index) => (
            <p key={index}>{line}</p>
          ))}
        </section>
      )}
      {error && (
        <OutcomeLine
          ref={outcome}
          className={css.outcome}
          outcome={{ kind: retry ? "failed" : "refused", message: error }}
        />
      )}
    </ActionDialog>
  );
}
