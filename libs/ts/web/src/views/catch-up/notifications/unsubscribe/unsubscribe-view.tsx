"use client";

import type { ReactNode } from "react";
import { useTranslations } from "#translator";
import type { Translate } from "@lorebay/ui/messages";
import { Logo } from "@lorebay/ui/logo";
import { Button } from "@lorebay/ui/button";
import {
  FocusedPage,
  FocusedPageLead,
  FocusedPageLoading,
} from "@lorebay/ui/focused-page";
import { Link } from "@lorebay/ui/link";
import { Notice } from "@lorebay/ui/notice";
import { Seal } from "@lorebay/ui/seal";
import { useContext } from "react";
import { FrameWebBase } from "../../../../shell/app-frame";
import {
  allowedRouteHref,
  basedRouteHref,
  followRouteLink,
  type RouteNavigation,
} from "../../../../shell/route-navigation";
import styles from "./unsubscribe-view.module.css";

export type UnsubscribeCategory = "waiting-on-you" | "digest";

type Settings = {
  settingsHref?: string;
  navigation: RouteNavigation;
  webBase?: string;
};

type Submit =
  | {
      unsubscribeAction: (data: FormData) => void | Promise<void>;
      onUnsubscribe?: never;
    }
  | { unsubscribeAction?: never; onUnsubscribe: () => void };

type Submission = Submit & {
  submission?: "busy" | "offline";
  error?: string;
};

export type UnsubscribeViewProps = Settings &
  (
    | ({
        state: "confirm";
        category: UnsubscribeCategory;
        onKeep?: () => void;
        keepHref?: string;
        keepAction?: (data: FormData) => void | Promise<void>;
      } & Submission)
    | ({ state: "kept"; category: UnsubscribeCategory } & Submission)
    | { state: "off"; category: UnsubscribeCategory }
    | { state: "invalid" }
    | { state: "loading" }
  );

type CategoryCopy = {
  offTitle: ReactNode;
  question: string;
  confirm: string;
  off: string;
  kept: string;
  action: string;
  cancel: string;
  busy: string;
};

function categoryCopy(
  t: Translate,
  category: UnsubscribeCategory,
): CategoryCopy {
  const brand = t("brand");
  const line = (chunks: ReactNode) => (
    <span className={styles.receiptTitleLine}>{chunks}</span>
  );
  if (category === "waiting-on-you") {
    return {
      offTitle: t.rich("web.catchUp.unsubscribe.waitingOnYou.offTitle", {
        line,
      }),
      question: t("web.catchUp.unsubscribe.waitingOnYou.question"),
      confirm: t("web.catchUp.unsubscribe.waitingOnYou.confirm"),
      off: t("web.catchUp.unsubscribe.waitingOnYou.off"),
      kept: t("web.catchUp.unsubscribe.waitingOnYou.kept"),
      action: t("web.catchUp.unsubscribe.waitingOnYou.action"),
      cancel: t("web.catchUp.unsubscribe.waitingOnYou.cancel"),
      busy: t("web.catchUp.unsubscribe.waitingOnYou.busy"),
    };
  }
  return {
    offTitle: t.rich("web.catchUp.unsubscribe.digest.offTitle", { line }),
    question: t("web.catchUp.unsubscribe.digest.question"),
    confirm: t("web.catchUp.unsubscribe.digest.confirm", { brand }),
    off: t("web.catchUp.unsubscribe.digest.off", { brand }),
    kept: t("web.catchUp.unsubscribe.digest.kept"),
    action: t("web.catchUp.unsubscribe.digest.action"),
    cancel: t("web.catchUp.unsubscribe.digest.cancel"),
    busy: t("web.catchUp.unsubscribe.digest.busy"),
  };
}

function OfflineNotice() {
  const t = useTranslations();
  return (
    <Notice variant="tinted" tone="warning" role="alert">
      {t("web.catchUp.unsubscribe.offline")}
    </Notice>
  );
}

function TurnOff({
  words,
  onUnsubscribe,
  unsubscribeAction,
  submission,
  primary,
}: Submission & {
  words: CategoryCopy;
  primary?: boolean;
}) {
  const button = (
    <Button
      type={unsubscribeAction ? "submit" : "button"}
      size="lg"
      variant={primary ? "primary" : "secondary"}
      loading={submission === "busy"}
      loadingLabel={words.busy}
      onClick={onUnsubscribe}
    >
      {words.action}
    </Button>
  );
  return unsubscribeAction ? (
    <form action={unsubscribeAction}>{button}</form>
  ) : (
    button
  );
}

export function UnsubscribeView(props: UnsubscribeViewProps) {
  const t = useTranslations();
  const inheritedBase = useContext(FrameWebBase);
  const base = props.webBase ?? inheritedBase;
  const navigation = props.navigation;
  const settingsHref = allowedRouteHref(
    base,
    navigation,
    props.settingsHref ?? basedRouteHref(base, "settings_notifications"),
    "settings_notifications",
  );
  const followSettings = settingsHref
    ? (event: React.MouseEvent<HTMLAnchorElement>) => {
        followRouteLink(event, settingsHref, navigation.onNavigate);
      }
    : undefined;
  switch (props.state) {
    case "loading":
      return (
        <FocusedPageLoading
          label={t("web.catchUp.unsubscribe.loading")}
          shape="form"
        />
      );
    case "invalid":
      return (
        <FocusedPage
          fullScreen
          align="center"
          brand={<Logo size="lg" />}
          trust={<Seal pose="not-found" size="moment" />}
          titleSize="section"
          title={<h1>{t("web.catchUp.unsubscribe.invalidTitle")}</h1>}
          description={
            <FocusedPageLead>
              {t("web.catchUp.unsubscribe.invalidDescription")}
            </FocusedPageLead>
          }
          actionLayout="stack"
          primaryAction={
            settingsHref && (
              <Button
                size="lg"
                variant="primary"
                render={<a href={settingsHref} onClick={followSettings} />}
              >
                {t("web.catchUp.unsubscribe.openSettings")}
              </Button>
            )
          }
        />
      );
    case "confirm": {
      const keepHref = allowedRouteHref(
        base,
        navigation,
        props.keepHref,
        "unsubscribe",
      );
      const words = categoryCopy(t, props.category);
      const keep = (keepHref || props.onKeep || props.keepAction) && (
        <Button
          size="lg"
          type={props.keepAction ? "submit" : "button"}
          disabled={props.submission === "busy"}
          render={
            !props.keepAction && keepHref ? <a href={keepHref} /> : undefined
          }
          onClick={(event) => {
            if (props.keepAction) return;
            if (keepHref) followRouteLink(event, keepHref, props.onKeep);
            else props.onKeep?.();
          }}
        >
          {words.cancel}
        </Button>
      );
      return (
        <FocusedPage
          fullScreen
          align="center"
          className={styles.confirm}
          brand={<Logo size="lg" />}
          titleSize="section"
          title={<h1>{words.question}</h1>}
          description={<FocusedPageLead>{words.confirm}</FocusedPageLead>}
          primaryAction={<TurnOff {...props} words={words} primary />}
          secondaryAction={
            props.keepAction ? (
              <form action={props.keepAction}>{keep}</form>
            ) : (
              keep
            )
          }
        >
          {props.submission === "offline" && <OfflineNotice />}
          {props.error && (
            <Notice tone="danger" role="alert">
              {props.error}
            </Notice>
          )}
        </FocusedPage>
      );
    }
    case "kept":
    case "off": {
      const kept = props.state === "kept";
      const words = categoryCopy(t, props.category);
      const offline = kept && props.submission === "offline";
      return (
        <FocusedPage
          fullScreen
          align="center"
          brand={<Logo size="lg" />}
          title={
            kept ? (
              <h1>{t("web.catchUp.unsubscribe.keptTitle")}</h1>
            ) : (
              <h1>{words.offTitle}</h1>
            )
          }
          trust={
            <Seal
              pose={offline ? "offline" : kept ? "email-sent" : "empty"}
              size="moment"
            />
          }
          description={
            <FocusedPageLead>{kept ? words.kept : words.off}</FocusedPageLead>
          }
          actionLayout="stack"
          primaryAction={
            kept ? (
              <TurnOff {...props} words={words} />
            ) : (
              settingsHref && (
                <Button
                  size="lg"
                  render={<a href={settingsHref} onClick={followSettings} />}
                >
                  {t("web.catchUp.unsubscribe.allSettings")}
                </Button>
              )
            )
          }
          secondaryAction={
            kept &&
            settingsHref && (
              <div className={styles.settings}>
                <Link href={settingsHref} onClick={followSettings}>
                  {t("web.catchUp.unsubscribe.allSettings")}
                </Link>
              </div>
            )
          }
        >
          {offline && <OfflineNotice />}
          {kept && props.error && (
            <Notice tone="danger" role="alert">
              {props.error}
            </Notice>
          )}
        </FocusedPage>
      );
    }
  }
}
