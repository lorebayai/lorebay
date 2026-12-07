import { Button } from "@lorebay/ui/button";
import { useLayoutEffect, useRef, useState } from "react";
import { NotificationSettingsStory } from "./me-page";
import {
  UnsubscribeView,
  type UnsubscribeViewProps,
} from "../views/catch-up/notifications/unsubscribe/unsubscribe-view";
import { everySurface } from "./frame";
import { waysInAddresses } from "./ways-in";
import styles from "./ways-in-story.module.css";

export type UnsubscribeState =
  | "confirm"
  | "off"
  | "on"
  | "invalid"
  | "slow"
  | "offline"
  | "loading"
  | "digest"
  | "digest-off"
  | "digest-on"
  | "worst-case";

type State = UnsubscribeState;
type Screen = "confirm" | "on" | "off" | "invalid" | "loading";
type Outcome = "works" | "slow" | "offline" | "invalid";

export function UnsubscribeStory({ state }: { state: State }) {
  return <UnsubscribeScenario key={state} start={state} />;
}

function UnsubscribeScenario({ start }: { start: State }) {
  const [screen, setScreen] = useState<Screen>(
    start === "digest-on"
      ? "on"
      : start === "digest-off"
        ? "off"
        : start === "slow" ||
            start === "offline" ||
            start === "worst-case" ||
            start === "digest"
          ? "confirm"
          : start,
  );
  const [outcome, setOutcome] = useState<Outcome>("works");
  const [submission, setSubmission] = useState<"busy" | "offline" | undefined>(
    start === "slow" ? "busy" : start === "offline" ? "offline" : undefined,
  );
  const [waitingPreview, setWaitingPreview] = useState(start === "slow");
  const [mutations, setMutations] = useState(0);
  const [showSettings, setShowSettings] = useState(false);
  const timer = useRef<number>(undefined);
  const root = useRef<HTMLDivElement>(null);
  const arrived = useRef(false);
  const category = start.startsWith("digest")
    ? ({ category: "digest" } as const)
    : ({ category: "waiting-on-you" } as const);
  const settingsHref = waysInAddresses.notifications;

  useLayoutEffect(() => {
    if (arrived.current) {
      const heading = root.current?.querySelector("h1");
      if (heading) {
        heading.tabIndex = -1;
        heading.focus({ preventScroll: true });
      }
    }
    arrived.current = true;
  }, [screen, showSettings]);

  function unsubscribe() {
    if (submission === "busy" || timer.current !== undefined) return;
    setSubmission("busy");
    timer.current = window.setTimeout(
      () => {
        timer.current = undefined;
        if (outcome === "offline") {
          setSubmission("offline");
          return;
        }
        setSubmission(undefined);
        if (outcome === "invalid") {
          setScreen("invalid");
          return;
        }
        setMutations((count) => count + 1);
        setScreen("off");
      },
      outcome === "slow" ? 3000 : 120,
    );
  }

  const settings: {
    settingsHref: string;
    onSettings: React.MouseEventHandler<HTMLAnchorElement>;
  } = {
    settingsHref,
    onSettings: (event) => {
      event.preventDefault();
      setShowSettings(true);
    },
  };

  const navigation = { released: everySurface };
  let view: UnsubscribeViewProps;
  switch (screen) {
    case "confirm":
      view = {
        navigation,
        state: screen,
        ...category,
        onUnsubscribe: unsubscribe,
        onKeep: () => {
          if (submission === "busy") return;
          setScreen("on");
        },
        submission,
      };
      break;
    case "on":
      view = {
        navigation,
        state: "kept",
        ...category,
        ...settings,
        onUnsubscribe: unsubscribe,
        submission,
      };
      break;
    case "off":
      view = { navigation, state: screen, ...category, ...settings };
      break;
    case "invalid":
      view = { navigation, state: screen, ...settings };
      break;
    default:
      view = { navigation, state: "loading" };
  }

  return (
    <div ref={root}>
      {showSettings ? (
        <NotificationSettingsStory
          scenario={
            screen === "off"
              ? category.category === "digest"
                ? "digest-off"
                : "waiting-off"
              : "default"
          }
        />
      ) : (
        <UnsubscribeView {...view} />
      )}
      <details className={styles.preview}>
        <summary>Unsubscribe story controls</summary>
        <div className={styles.controls}>
          <label>
            When it&apos;s sent{" "}
            <select
              value={outcome}
              onChange={(event) => {
                setOutcome(event.target.value as Outcome);
              }}
            >
              <option value="works">Works</option>
              <option value="slow">Slow</option>
              <option value="offline">Offline</option>
              <option value="invalid">Invalid link</option>
            </select>
          </label>
          <p>Mock preference writes: {mutations}</p>
          {waitingPreview && (
            <Button
              onClick={() => {
                setSubmission(undefined);
                setWaitingPreview(false);
              }}
            >
              Finish waiting
            </Button>
          )}
        </div>
      </details>
    </div>
  );
}
