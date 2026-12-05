"use client";

import { Button } from "@lorebay/ui/button";
import { Notice } from "@lorebay/ui/notice";
import { useContext, useEffect, useRef, useState, type ReactNode } from "react";
import { FrameWebBase } from "../../../../shell/app-frame";
import {
  viewStateKey,
  routeIsVisible,
  sceneRouteHref,
  sceneScopeKey,
  type SceneNavigation,
} from "../../../../shell/route-navigation";
import { isReleased } from "../../../../release";
import {
  goalProofAccessKey,
  ProofCheck,
} from "../../requests/step-up/evidence";
import {
  claimedChecks,
  goalConfirmationKey,
  matchedClaimPasses,
} from "../../requests/step-up/model";
import type { GoalConfirmation } from "../../../../api/goal-confirmation";
import { Cancel, DecisionShell } from "../decision-shell/decision-shell";
import css from "../decision-shell/decision-shell.module.css";
import { ReasonDecision } from "./reason-decision";

export interface ConfirmAchievedViewProps extends SceneNavigation {
  goalKey: string;
  requestId: string;
  subject: {
    spaceId: string;
    goalKey: string;
    requestId: string;
    revision: number;
  };
  mayDecide: boolean;
  context: ReactNode;
  agent: string;
  preview: GoalConfirmation;
  review?: boolean;
  phone: boolean;
  focused?: boolean;
  error?: string;
  onClose: () => void;
  onConfirm: (
    requestId: string,
    revision: number,
    passes: readonly string[],
  ) => void;
  onNotYet: (reason: string) => void;
}

export function ConfirmAchievedView(props: ConfirmAchievedViewProps) {
  const frameBase = useContext(FrameWebBase);
  const base = props.webBase ?? frameBase;
  const {
    subject,
    goalKey,
    spaceId,
    requestId,
    navigation,
    review,
    focused,
    preview,
  } = props;
  if (
    !sceneRouteHref(base, props, "goal", goalKey) ||
    !isReleased("achievement_requests", navigation.released) ||
    subject.spaceId !== spaceId ||
    subject.goalKey !== goalKey ||
    subject.requestId !== requestId ||
    ((review || focused) && !routeIsVisible(navigation, "step_up_link"))
  )
    return null;
  const authorized = !!(
    props.mayDecide && navigation.permissions?.has("write_content")
  );
  return (
    <ScopedConfirmation
      key={viewStateKey(
        sceneScopeKey(props, requestId),
        subject.revision,
        goalConfirmationKey(preview),
        goalProofAccessKey(base, navigation, spaceId, preview),
        authorized,
      )}
      {...props}
      webBase={base}
      mayDecide={authorized}
    />
  );
}

function ScopedConfirmation({
  context,
  agent,
  preview,
  subject,
  requestId,
  mayDecide,
  spaceId,
  navigation,
  webBase = "",
  review,
  phone,
  focused,
  error,
  onClose,
  onConfirm,
  onNotYet,
}: ConfirmAchievedViewProps) {
  const [picked, setPicked] = useState<ReadonlySet<string>>(() => new Set());
  const submitted = useRef(false);
  const [deferring, setDeferring] = useState(false);
  const [returning, setReturning] = useState(false);
  const [origin] = useState(() =>
    typeof document !== "undefined" &&
    document.activeElement instanceof HTMLElement
      ? document.activeElement
      : null,
  );
  const notYet = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    if (focused && returning && !deferring)
      notYet.current?.focus({ preventScroll: true });
  }, [deferring, focused, returning]);
  const claims = claimedChecks(preview);
  const passes = matchedClaimPasses(preview, picked);
  const remaining = claims.length - passes.length;
  const exact = subject.revision === preview.revision;
  const eligible =
    mayDecide && exact && (claims.length === 0 || (review && remaining === 0));
  if (deferring && mayDecide && exact)
    return (
      <ReasonDecision
        title="Not yet"
        label="What remains?"
        submit="Keep goal open"
        hint={`Your reason goes to ${agent} at its next call.`}
        context={context}
        phone={phone}
        focused={focused}
        onClose={onClose}
        onCancel={() => {
          setReturning(true);
          setDeferring(false);
        }}
        onSend={(reason) => {
          if (submitted.current) return;
          submitted.current = true;
          onNotYet(reason);
        }}
      />
    );
  return (
    <DecisionShell
      title={review ? "Review checks & confirm" : "Confirm achieved"}
      context={context}
      phone={phone}
      focused={focused}
      onClose={onClose}
      initialFocus={returning ? () => notYet.current : undefined}
      returnFocus={origin}
      actions={
        <>
          <Button
            variant="primary"
            size={phone ? "touch" : "lg"}
            disabled={!eligible}
            onClick={() => {
              if (!eligible || submitted.current) return;
              submitted.current = true;
              onConfirm(requestId, preview.revision, passes);
            }}
          >
            Confirm achieved
          </Button>
          {review && remaining > 0 && (
            <span role="status" className={css.footNote}>
              {remaining} to check
            </span>
          )}
          {mayDecide && exact && (
            <Button
              ref={notYet}
              size={phone ? "touch" : "lg"}
              onClick={() => {
                setReturning(false);
                setDeferring(true);
              }}
            >
              Not yet…
            </Button>
          )}
          <Cancel phone={phone} onClick={onClose} />
        </>
      }
    >
      {error && (
        <Notice tone="danger" role="alert">
          {error}
        </Notice>
      )}
      {!exact && (
        <Notice tone="stale">
          The goal changed. Read the current checks before deciding.
        </Notice>
      )}
      <ul className={css.list} aria-label="Goal checks">
        {preview.checks.map((check) => (
          <ProofCheck
            key={check.key}
            check={check}
            base={webBase}
            navigation={navigation}
            spaceId={spaceId}
            checked={picked.has(check.key)}
            mayCheck={Boolean(review && mayDecide && exact)}
            disabled={!mayDecide || !exact}
            onCheck={(pass) => {
              setPicked((current) => {
                const next = new Set(current);
                if (pass) next.add(check.key);
                else next.delete(check.key);
                return next;
              });
            }}
          />
        ))}
      </ul>
      {preview.effects.map((effect, index) => (
        <p key={index}>{effect}</p>
      ))}
      {!!preview.spend.length && (
        <section aria-label="Reported spend">
          {preview.spend.map((line, index) => (
            <p key={index}>{line}</p>
          ))}
        </section>
      )}
    </DecisionShell>
  );
}

export function ConfirmAchievedShortLink(
  props: Omit<ConfirmAchievedViewProps, "focused">,
) {
  return <ConfirmAchievedView {...props} focused />;
}
