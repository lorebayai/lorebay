"use client";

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
  navigation?: RouteNavigation;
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

const copy = {
  "waiting-on-you": {
    name: "Request emails",
    question: "Turn off request emails?",
    confirm: "When off, requests still show in your Inbox.",
    off: "Requests still show in your Inbox.",
    kept: "Request emails follow your email settings.",
    action: "Turn them off",
    cancel: "Keep them on",
    busy: "Turning them off…",
    status: "are off",
  },
  digest: {
    name: "The digest",
    question: "Turn off the digest?",
    confirm: "When off, updates still show in Lorebay.",
    off: "Updates still show in Lorebay.",
    kept: "The digest follows your email settings.",
    action: "Turn it off",
    cancel: "Keep it on",
    busy: "Turning it off…",
    status: "is off",
  },
} satisfies Record<
  UnsubscribeCategory,
  {
    name: string;
    question: string;
    confirm: string;
    off: string;
    kept: string;
    action: string;
    cancel: string;
    busy: string;
    status: string;
  }
>;

function OfflineNotice() {
  return (
    <Notice variant="tinted" tone="warning" role="alert">
      You&apos;re offline, so nothing was sent. Try again when you&apos;re back.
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
  words: (typeof copy)[UnsubscribeCategory];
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
  const inheritedBase = useContext(FrameWebBase);
  const base = props.webBase ?? inheritedBase;
  const navigation = props.navigation ?? {};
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
      return <FocusedPageLoading label="Loading unsubscribe…" shape="form" />;
    case "invalid":
      return (
        <FocusedPage
          fullScreen
          brand={<Logo />}
          titleSize="section"
          title={<h1>This unsubscribe link doesn&apos;t work.</h1>}
          description={
            <FocusedPageLead>
              Change your email in Settings › Notifications.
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
                Open your email settings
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
      const words = copy[props.category];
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
          brand={<Logo />}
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
      const words = copy[props.category];
      const offline = kept && props.submission === "offline";
      return (
        <FocusedPage
          fullScreen
          brand={<Logo />}
          title={
            kept ? (
              <h1>Your email settings are unchanged.</h1>
            ) : (
              <h1>
                <span className={styles.receiptTitleLine}>{words.name}</span>{" "}
                <span className={styles.receiptTitleLine}>{words.status}</span>
              </h1>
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
                  All your email settings
                </Button>
              )
            )
          }
          secondaryAction={
            kept &&
            settingsHref && (
              <div className={styles.settings}>
                <Link href={settingsHref} onClick={followSettings}>
                  All your email settings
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
