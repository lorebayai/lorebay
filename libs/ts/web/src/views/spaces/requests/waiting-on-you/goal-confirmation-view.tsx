"use client";

import { Button } from "@lorebay/ui/button";
import { Link } from "@lorebay/ui/link";
import { Notice } from "@lorebay/ui/notice";

import type { GoalConfirmation } from "../../../../api/goal-confirmation";
import { ActionDialog } from "../../../../shell/dialog-parts";
import {
  allowedRouteHref,
  followRouteLink,
  type RouteNavigation,
} from "../../../../shell/route-navigation";

import css from "./decision-view.module.css";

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
  spaceId?: string;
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
  return (
    <ActionDialog
      title="Confirm achieved"
      backLabel="Back to Inbox"
      phone={phone}
      onClose={onClose}
      actions={
        <>
          <Button
            size={phone ? "touch" : "lg"}
            variant="ghost"
            onClick={onClose}
          >
            Cancel
          </Button>
          {retry ? (
            <Button variant="primary" onClick={retry} disabled={pending}>
              Try again
            </Button>
          ) : left && handoff ? (
            <Button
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
              variant="primary"
              disabled={left > 0 || pending}
              onClick={onConfirm}
            >
              Confirm achieved
            </Button>
          )}
        </>
      }
    >
      {error && (
        <Notice tone="danger" role="alert">
          {error}
        </Notice>
      )}
      {left > 0 && <p role="status">{left} to check</p>}
      <ol aria-label="Checks" className={css.goalChecks}>
        {preview.checks.map((check) => (
          <li key={check.key}>
            <strong>
              {check.key} · {check.wording}
            </strong>
            <div className={css.goalFinding}>
              {check.state_line} · {check.source}
            </div>
            {"corroboration" in check && check.corroboration && (
              <p>{check.corroboration}</p>
            )}
            {check.evidence.length ? (
              <ul>
                {check.evidence.map(
                  ({ label, href: address, attached }, index) => {
                    const href = allowedRouteHref(
                      base,
                      navigation,
                      address ?? undefined,
                      undefined,
                      { spaceId },
                    );
                    return (
                      <li key={index}>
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
                            {label}
                          </Link>
                        ) : (
                          label
                        )}
                        {attached && <> · {attached}</>}
                      </li>
                    );
                  },
                )}
              </ul>
            ) : (
              <p>No evidence linked</p>
            )}
          </li>
        ))}
      </ol>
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
    </ActionDialog>
  );
}
