"use client";

import { useTranslations } from "#translator";
import { ChevronRight, Ellipsis, ListChecks } from "lucide-react";
import {
  useEffect,
  useImperativeHandle,
  useRef,
  useState,
  type Ref,
} from "react";
import { Icon } from "../../../icon";
import {
  WidgetFrame,
  type WidgetFrameProps,
  type WidgetFrameState,
} from "../../../patterns/widget-frame";
import { IconButton } from "../../../primitives/icon-button";
import {
  Menu,
  MenuContent,
  MenuItem,
  MenuTrigger,
} from "../../../primitives/menu";
import { Link } from "../../../primitives/link";
import { VisuallyHidden } from "../../../primitives/visually-hidden";
import { cx } from "../../../styles/cx";
import {
  SetupSteps,
  setupWords,
  type SetupActivity,
  type SetupStep,
  type SetupStepsProps,
} from "../../spaces/setup-card";
import {
  useGetStartedVisibility,
  type GetStartedRestoreState,
  type GetStartedVisibility,
} from "./get-started-visibility";
import styles from "./get-started.module.css";

export interface GetStartedEligibility {
  step: SetupStep | "complete";
  /** The caller resolves whether the reader has only Space Viewer access. */
  viewer?: boolean;
  hidden?: boolean;
}

/** Use in the board registry to exclude the cell from its read-only layout. */
export function isGetStartedHidden({
  step,
  viewer,
  hidden,
}: GetStartedEligibility): boolean {
  return viewer === true || hidden === true || step === "complete";
}

export interface GetStartedProps
  extends
    Pick<
      WidgetFrameProps,
      | "className"
      | "cardClassName"
      | "headingBefore"
      | "headingLevel"
      | "headerActions"
      | "scope"
      | "menu"
      | "size"
    >,
    Pick<
      SetupStepsProps,
      "data" | "connectHref" | "goalHref" | "setupCardLine"
    >,
    Omit<GetStartedEligibility, "hidden"> {
  state?:
    | { kind: "ready" | "loading" }
    | { kind: "failed"; onRetry: () => void; retrying?: boolean };
  onConnect?: () => void | Promise<void>;
  /** Resolve after the active join prompt reaches the clipboard. */
  onCopyJoinPrompt?: () => void | Promise<void>;
  visibility?: GetStartedVisibility;
  /** Board edit mode retains layout controls for a registered hidden widget. */
  editing?: boolean;
  /** The Gallery can show the setup form without exposing its actions. */
  preview?: boolean;
}

function OptionalSetup({
  connectHref,
  goalHref,
  disclosureRef,
  initiallyOpen,
}: Pick<GetStartedProps, "connectHref" | "goalHref"> & {
  disclosureRef: Ref<HTMLDetailsElement>;
  initiallyOpen: boolean;
}) {
  const words = setupWords(useTranslations());
  const [open] = useState(initiallyOpen);
  return (
    <ul className={styles.optional} role="list">
      <li>
        <details ref={disclosureRef} open={open}>
          <summary className={styles.go}>
            {words.bringYourOwn}
            <Icon icon={ChevronRight} className={styles.chevron} />
          </summary>
          <ol className={styles.substeps} role="list">
            <li>
              <span className={styles.marker} aria-hidden="true">
                1
              </span>
              <Link href={connectHref} className={styles.connectLink}>
                <span>{words.connectTool}</span>
                <Icon icon={ChevronRight} className={styles.smallIcon} />
              </Link>
            </li>
            <li>
              <span className={styles.marker} aria-hidden="true">
                2
              </span>
              <span>{words.pastePrompt}</span>
            </li>
          </ol>
        </details>
      </li>
      <li>
        <a className={styles.go} href={goalHref}>
          {words.setGoal}
          <Icon icon={ChevronRight} className={styles.chevron} />
        </a>
      </li>
    </ul>
  );
}

function SetupBody({
  data,
  step,
  size,
  connectHref,
  goalHref,
  setupCardLine,
  onConnect,
  onCopyJoinPrompt,
  interactive,
  initialCopied,
  ref,
}: Pick<
  GetStartedProps,
  | "data"
  | "connectHref"
  | "goalHref"
  | "setupCardLine"
  | "onConnect"
  | "onCopyJoinPrompt"
> & {
  step: "connect" | "join";
  size: NonNullable<SetupStepsProps["size"]>;
  interactive: boolean;
  initialCopied: boolean;
  ref: Ref<{ copied: boolean }>;
}) {
  const t = useTranslations();
  const words = setupWords(t);
  const [activity, setActivity] = useState<SetupActivity | undefined>(
    initialCopied ? "copied" : undefined,
  );
  const [message, setMessage] = useState("");
  const [announcement, setAnnouncement] = useState("");
  const busy = useRef(false);

  useImperativeHandle(ref, () => ({ copied: activity === "copied" }), [
    activity,
  ]);

  async function act(action: () => void | Promise<void>) {
    if (busy.current || activity === "copied") return;
    busy.current = true;
    const joining = step === "join";
    setMessage("");
    setActivity(joining ? "copying" : "connecting");
    try {
      await action();
      if (joining) {
        setActivity("copied");
        setAnnouncement(words.copiedAnnounce(`\u2068${data.tool}\u2069`));
      } else {
        setActivity(undefined);
        setAnnouncement(
          t("ui.homeOnlyWidgets.getStarted.toolConnected", {
            tool: `\u2068${data.tool}\u2069`,
          }),
        );
      }
    } catch {
      setActivity(undefined);
      setMessage(
        joining
          ? t("ui.homeOnlyWidgets.getStarted.copyFailed")
          : words.connectFailed,
      );
    } finally {
      busy.current = false;
    }
  }

  return (
    <>
      <SetupSteps
        data={data}
        step={step}
        size={size}
        connectHref={connectHref}
        goalHref={goalHref}
        setupCardLine={setupCardLine}
        activity={activity}
        message={message}
        onConnect={
          !interactive
            ? () => undefined
            : onConnect &&
              (() => {
                void act(onConnect);
              })
        }
        onCopy={
          !interactive
            ? () => undefined
            : onCopyJoinPrompt &&
              (() => {
                void act(onCopyJoinPrompt);
              })
        }
      />
      <VisuallyHidden role="status">{announcement}</VisuallyHidden>
    </>
  );
}

function GetStartedFrame({
  data,
  step,
  viewer,
  size = "M",
  state = { kind: "ready" },
  editing,
  preview,
  visibility,
  connectHref,
  goalHref,
  setupCardLine,
  onConnect,
  onCopyJoinPrompt,
  headerActions,
  cardClassName,
  headingBefore,
  menu,
  scope,
  ...frame
}: GetStartedProps) {
  const words = setupWords(useTranslations());
  const disclosureRef = useRef<HTMLDetailsElement>(null);
  const setupRef = useRef<{ copied: boolean }>(null);
  const hidden = isGetStartedHidden({
    step,
    viewer,
    hidden: visibility?.hidden,
  });
  const active = !editing && !preview;
  const setupReady = state.kind === "ready";
  const restored = preview ? undefined : visibility?.restored;
  const consumeRestored = visibility?.consumeRestored;
  useEffect(() => {
    if (!hidden && setupReady && restored) consumeRestored?.(restored);
  }, [consumeRestored, hidden, restored, setupReady]);

  if (hidden && !editing) return null;

  const expanded =
    restored?.kind === "disclosure" &&
    restored.connectHref === connectHref &&
    restored.goalHref === goalHref;
  const copied =
    restored?.kind === "copied" &&
    restored.data.tool === data.tool &&
    restored.data.space === data.space &&
    restored.data.agent === data.agent;

  function hide(keyboard: boolean) {
    if (!active || hidden || !setupReady) return;
    let restore: GetStartedRestoreState | undefined;
    if (step === "optional" && disclosureRef.current?.open) {
      restore = { kind: "disclosure", connectHref, goalHref };
    } else if (step === "join" && setupRef.current?.copied) {
      restore = { kind: "copied", data };
    }
    visibility?.hide(keyboard, restore);
  }

  const frameState: WidgetFrameState = hidden
    ? { kind: "ready" }
    : state.kind === "loading"
      ? { kind: "loading", shape: "rows" }
      : state.kind === "failed"
        ? { ...state, onRetry: active ? state.onRetry : () => undefined }
        : { kind: "ready" };
  return (
    <WidgetFrame
      {...frame}
      title={words.title}
      icon={ListChecks}
      size={size}
      inert={preview}
      aria-hidden={preview}
      data-agent-hidden={preview || undefined}
      state={frameState}
      cardClassName={cx(styles.card, cardClassName)}
      headingBefore={preview ? undefined : headingBefore}
      menu={preview ? undefined : menu}
      scope={preview ? undefined : scope}
      headerActions={
        !preview && (
          <>
            {headerActions}
            {active && setupReady && !hidden && (
              <Menu presentation={size === "phone" ? "sheet" : undefined}>
                <MenuTrigger
                  render={
                    <IconButton
                      ref={visibility?.hideRef}
                      icon={Ellipsis}
                      label={words.menu}
                    />
                  }
                />
                <MenuContent aria-label={words.menu} align="end">
                  <MenuItem
                    onSelect={(_, details) => {
                      hide(details.source === "keyboard");
                    }}
                  >
                    {words.hide}
                  </MenuItem>
                </MenuContent>
              </Menu>
            )}
          </>
        )
      }
    >
      {!hidden && setupReady && step !== "complete" && (
        <div inert={editing} aria-hidden={editing}>
          {step === "optional" ? (
            <>
              <OptionalSetup
                {...{ connectHref, goalHref, disclosureRef }}
                initiallyOpen={expanded}
              />
              {setupCardLine}
            </>
          ) : (
            <SetupBody
              key={`${step}:${data.tool}:${data.space}:${data.agent}`}
              {...{
                data,
                step,
                connectHref,
                goalHref,
                setupCardLine,
                onConnect,
                onCopyJoinPrompt,
              }}
              size={size === "phone" ? "S" : size}
              interactive={active}
              initialCopied={step === "join" && copied}
              ref={setupRef}
            />
          )}
        </div>
      )}
    </WidgetFrame>
  );
}

function StandaloneGetStarted(props: GetStartedProps) {
  const visibility = useGetStartedVisibility({
    eligible: !isGetStartedHidden(props),
  });
  return (
    <>
      <GetStartedFrame {...props} visibility={visibility} />
      {visibility.feedback}
    </>
  );
}

export function GetStarted(props: GetStartedProps) {
  return props.visibility || props.preview ? (
    <GetStartedFrame {...props} />
  ) : (
    <StandaloneGetStarted {...props} />
  );
}
