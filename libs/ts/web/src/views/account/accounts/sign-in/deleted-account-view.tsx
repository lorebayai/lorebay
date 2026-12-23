"use client";

import { AddressStateView } from "../../../../shell/not-found/address-state-view";
import { Button } from "@lorebay/ui/button";
import { FocusedPageLead } from "@lorebay/ui/focused-page";
import { Link } from "@lorebay/ui/link";
import { Seal } from "@lorebay/ui/seal";
import { Skeleton } from "@lorebay/ui/skeleton";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import { useId } from "react";
import {
  AccountAlert,
  AccountFocused,
  type AccountFormAction,
  type AccountFormControls,
  type AccountNotice,
} from "../sign-up/account-parts";
import styles from "./deleted-account-view.module.css";

type Completion =
  | { state: "deleted"; organizations: readonly string[] }
  | { state: "signed-out" };

export type DeletedAccountViewProps =
  | {
      state?: "other-browser";
      onContinue: () => void;
      formAction?: AccountFormAction;
      controls?: AccountFormControls;
      busy?: boolean;
      notice?: AccountNotice;
    }
  | (Completion & { signUpHref: string; onSignUp?: () => void })
  | { state: "loading" }
  | { state: "offline"; onRetry: () => void }
  | { state: "unknown" | "no-access"; onBack: () => void };

export function DeletedAccountView(props: DeletedAccountViewProps) {
  const formId = useId();

  if ("onBack" in props)
    return (
      <AddressStateView
        state={props.state}
        outside="standalone"
        onBack={props.onBack}
      />
    );
  if (props.state === "offline")
    return (
      <AddressStateView
        state="offline"
        outside="standalone"
        detail="Connect to the internet and try again."
        onRetry={props.onRetry}
      />
    );
  if (props.state === "loading") {
    return (
      <AccountFocused
        appearance="outcome"
        title={
          <>
            <VisuallyHidden>Loading</VisuallyHidden>
            <Skeleton className={styles.titleShape} />
          </>
        }
        trust={<Skeleton shape="block" className={styles.sealShape} />}
        aria-busy="true"
      >
        <div className={styles.loading} aria-hidden="true">
          <Skeleton />
          <Skeleton shape="block" className={styles.actionShape} />
        </div>
      </AccountFocused>
    );
  }
  const other = "onContinue" in props;
  const formAction = other
    ? (props.controls?.action ?? props.formAction)
    : undefined;
  const organizations = props.state === "deleted" ? props.organizations : [];
  const names = new Intl.ListFormat("en").format(organizations);
  const message = other
    ? "Continue to sign out of this browser."
    : props.state === "signed-out"
      ? "You’re signed out of this browser."
      : names
        ? `What you made in ${names} stays there as a former member’s work.`
        : undefined;

  return (
    <AccountFocused
      appearance="outcome"
      title={other ? "This account was deleted" : "Your account is deleted"}
      trust={<Seal pose="approved" size="moment" />}
      actionLayout="stack"
      status={
        props.state === "signed-out" ? "This browser has signed out" : undefined
      }
      primaryAction={
        other && (
          <Button
            size="page-action"
            variant="primary"
            type={formAction ? "submit" : "button"}
            form={formAction ? formId : undefined}
            loading={props.busy}
            onClick={formAction ? undefined : props.onContinue}
          >
            Continue
          </Button>
        )
      }
      secondaryAction={
        !other && (
          <Link
            className={styles.create}
            href={props.signUpHref}
            onClick={
              props.onSignUp &&
              ((event) => {
                if (
                  event.metaKey ||
                  event.ctrlKey ||
                  event.shiftKey ||
                  event.altKey
                )
                  return;
                event.preventDefault();
                props.onSignUp?.();
              })
            }
          >
            Create a new account
          </Link>
        )
      }
    >
      {formAction && other && (
        <form
          id={formId}
          action={formAction}
          onSubmit={props.controls?.onSubmit}
          hidden
        />
      )}
      {message && (
        <FocusedPageLead className={styles.message}>{message}</FocusedPageLead>
      )}
      {other && <AccountAlert notice={props.notice} />}
    </AccountFocused>
  );
}
