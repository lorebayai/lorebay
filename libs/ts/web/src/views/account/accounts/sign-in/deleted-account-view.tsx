"use client";

import { AddressStateView } from "../../../../shell/not-found/address-state-view";
import { Button } from "@lorebay/ui/button";
import { FocusedPageLead } from "@lorebay/ui/focused-page";
import { Link } from "@lorebay/ui/link";
import { Seal } from "@lorebay/ui/seal";
import { Skeleton } from "@lorebay/ui/skeleton";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import { useTranslations } from "#translator";
import { useId, type ReactNode } from "react";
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
  | (Completion & { signUpHref?: string; onSignUp?: () => void })
  | { state: "loading" }
  | { state: "offline"; onRetry: () => void }
  | { state: "unknown" | "no-access"; onBack: () => void };

export function DeletedAccountView(props: DeletedAccountViewProps) {
  const t = useTranslations();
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
        detail={t("web.account.deleted.offlineDetail")}
        onRetry={props.onRetry}
      />
    );
  if (props.state === "loading") {
    return (
      <AccountFocused
        appearance="outcome"
        bare
        title={
          <>
            <VisuallyHidden>{t("web.account.deleted.loading")}</VisuallyHidden>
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
  let message: ReactNode;
  if (props.state === "signed-out")
    message = t("web.account.deleted.signedOutMessage");
  else if (!other && organizations.length > 0)
    message = t.rich("web.account.deleted.staysInOrganizations", {
      count: organizations.length,
      organization: () => <bdi>{organizations[0]}</bdi>,
    });

  return (
    <AccountFocused
      appearance="outcome"
      bare
      title={t(
        other ? "web.account.deleted.otherTitle" : "web.account.deleted.title",
      )}
      trust={<Seal pose="approved" size="moment" />}
      actionLayout="stack"
      status={
        props.state === "signed-out"
          ? t("web.account.deleted.signedOutStatus")
          : undefined
      }
      primaryAction={
        other ? (
          <Button
            size="page-action"
            variant="primary"
            type={formAction ? "submit" : "button"}
            form={formAction ? formId : undefined}
            loading={props.busy}
            onClick={formAction ? undefined : props.onContinue}
          >
            {t("web.account.deleted.continue")}
          </Button>
        ) : (
          props.signUpHref && (
            <Button
              render={
                <Link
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
                />
              }
              className={styles.create}
              size="page-action"
              variant="primary"
            >
              {t("web.account.deleted.createNew")}
            </Button>
          )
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
