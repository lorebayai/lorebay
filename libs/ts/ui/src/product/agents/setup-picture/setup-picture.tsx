"use client";

import {
  Check,
  ChevronDown,
  ChevronLeft,
  ChevronRight,
  Copy,
  Hourglass,
  X,
} from "lucide-react";
import {
  useEffect,
  useEffectEvent,
  useId,
  useLayoutEffect,
  useRef,
  useState,
  useSyncExternalStore,
  type ReactNode,
} from "react";
import { Icon } from "../../../icon";
import { Button, type ButtonProps } from "../../../primitives/button";
import { IconButton } from "../../../primitives/icon-button";
import { LtrValue } from "../../../primitives/ltr-value";
import { Link } from "../../../primitives/link";
import {
  Popover,
  PopoverContent,
  PopoverTitle,
  PopoverTrigger,
} from "../../../primitives/popover";
import { VisuallyHidden } from "../../../primitives/visually-hidden";
import { ManualCopy } from "../../shared/manual-copy";
import { ToolPicker, type ToolId } from "../tool-picker";
import {
  prefersReducedMotion,
  SetupIllustration,
  type ConnectorField,
  type ConnectorTyping,
} from "./setup-illustration";
import styles from "./setup-picture.module.css";

const toolNames = {
  "claude-app": "Claude app",
  "claude-code": "Claude Code",
  codex: "Codex",
};

export type SetupPictureTool = keyof typeof toolNames;

const availableTools = ["claude-app", "claude-code", "codex"] as const;
const narrowQuery = "(max-width: 640px)";

type Path = "app" | "code" | "admin" | "waiting" | "connected";
type CopyKey = ConnectorField | "admin" | "command" | "prompt";
type CopyResult = "copied" | "failed";
type FocusTarget = "copy" | "tool" | "status" | "prompt";

export interface SetupPictureProps {
  space: string;
  agent: string;
  /** The tool connection values and prompt payload supplied by the screen. */
  connectorName: string;
  connectorAddress: string;
  adminLink: string;
  commands: Record<Exclude<SetupPictureTool, "claude-app">, string>;
  joinPrompt: string;
  connectHref: string;
  commandsHref: string;
  skillHref: string;
  agentsHref: string;
  defaultOpen?: boolean;
  initialTool?: SetupPictureTool;
  initialState?: "setup" | "admin" | "waiting" | "connected";
  /** Report the current connection attempt. A new attempt needs a fresh transition to true. */
  joined?: boolean;
  onJoinPromptCopied?: (tool: SetupPictureTool) => void;
}

function subscribeToNarrowScreen(onChange: () => void) {
  const media = window.matchMedia(narrowQuery);
  media.addEventListener("change", onChange);
  return () => {
    media.removeEventListener("change", onChange);
  };
}

function isNarrowScreen() {
  return window.matchMedia(narrowQuery).matches;
}

function isWideOnServer() {
  return false;
}

function initialPath(
  tool: SetupPictureTool,
  state: SetupPictureProps["initialState"],
): Path {
  if (state === "connected") return state;
  if (tool !== "claude-app") return "code";
  if (state === "admin" || state === "waiting") return state;
  return "app";
}

function CopyAction({
  children,
  result,
  ...props
}: ButtonProps & { result?: CopyResult }) {
  return (
    <Button {...props} successLabel="Copied" successful={result === "copied"}>
      {children}
    </Button>
  );
}

function CopyField({
  value,
  children,
}: {
  value: string;
  children: ReactNode;
}) {
  return (
    <div className={styles.copyField}>
      <code>{value}</code>
      {children}
    </div>
  );
}

export function SetupPicture({
  space,
  agent,
  connectorName,
  connectorAddress,
  adminLink,
  commands,
  joinPrompt,
  connectHref,
  commandsHref,
  skillHref,
  agentsHref,
  defaultOpen,
  initialTool = "claude-app",
  initialState,
  joined = false,
  onJoinPromptCopied,
}: SetupPictureProps) {
  const narrow = useSyncExternalStore(
    subscribeToNarrowScreen,
    isNarrowScreen,
    isWideOnServer,
  );
  const reasonId = useId();
  const skillId = useId();
  const [tool, setTool] = useState(initialTool);
  const [path, setPath] = useState(() =>
    initialPath(initialTool, initialState),
  );
  const [copied, setCopied] = useState<Partial<Record<CopyKey, true>>>({});
  const [feedback, setFeedback] = useState<
    Partial<Record<CopyKey, CopyResult>>
  >({});
  const [manual, setManual] = useState<{
    key: CopyKey;
    attempt: number;
    label: string;
    value: string;
  }>();
  const [typing, setTyping] = useState<ConnectorTyping>({});
  const [page, setPage] = useState<0 | 1>(0);
  const [skillOpen, setSkillOpen] = useState(false);
  const [skillDismissed, setSkillDismissed] = useState(false);
  const [joinProgress, setJoinProgress] = useState(() => ({
    signal: joined,
    tool: initialState === "connected" ? initialTool : null,
    confirmed: initialState === "connected" && joined,
  }));
  const timers = useRef(new Map<string, number>());
  const generation = useRef(0);
  const attempts = useRef<Partial<Record<CopyKey, number>>>({});
  const failedCopies = useRef(new Map<CopyKey, string>());
  const body = useRef<HTMLDivElement>(null);
  const content = useRef<HTMLDivElement>(null);
  const firstCopy = useRef<HTMLButtonElement>(null);
  const prompt = useRef<HTMLButtonElement>(null);
  const status = useRef<HTMLParagraphElement>(null);
  const joinedStatus = useRef<HTMLParagraphElement>(null);
  const focusTarget = useRef<FocusTarget | null>(null);
  const heightBeforeChange = useRef<number | null>(null);
  const motion = useRef<Animation[]>([]);

  // The screen can retain a true result from the preceding connection.
  // Only a new signal can confirm the tool requested by this attempt.
  if (joinProgress.signal !== joined) {
    setJoinProgress({
      ...joinProgress,
      signal: joined,
      confirmed:
        joinProgress.confirmed || (joined && joinProgress.tool === tool),
    });
  }
  const joinedThisTime = joinProgress.tool === tool && joinProgress.confirmed;
  const stepDone =
    (path === "app" && copied.name && copied.address) ||
    (path === "code" && copied.command) ||
    (path === "admin" && copied.admin);
  const ready = path === "connected" || path === "waiting" || Boolean(stepDone);
  const reason =
    path === "code"
      ? "Copy the command first"
      : path === "admin"
        ? "Copy the link for your admin first"
        : "Copy the name and address first";
  const toolName = toolNames[tool];

  useEffect(() => {
    const pending = timers.current;
    return () => {
      generation.current += 1;
      pending.forEach((timer) => {
        window.clearTimeout(timer);
      });
      pending.clear();
    };
  }, []);

  useLayoutEffect(() => {
    const target = focusTarget.current;
    focusTarget.current = null;
    const node =
      target === "copy"
        ? firstCopy.current
        : target === "prompt"
          ? prompt.current
          : target === "status"
            ? joinedThisTime
              ? joinedStatus.current
              : status.current
            : target === "tool"
              ? content.current?.querySelector<HTMLElement>(
                  'select, [role="radio"][aria-checked="true"]',
                )
              : null;
    node?.focus({ preventScroll: target === "status" });

    const panel = body.current;
    const from = heightBeforeChange.current;
    heightBeforeChange.current = null;
    if (!panel || from === null || prefersReducedMotion()) return;

    const to = panel.offsetHeight;
    const easing = getComputedStyle(panel)
      .getPropertyValue("--easing-out")
      .trim();
    motion.current = [
      ...(from !== to
        ? [
            panel.animate(
              [
                { height: `${String(from)}px`, overflow: "clip" },
                { height: `${String(to)}px`, overflow: "clip" },
              ],
              { duration: 260, easing },
            ),
          ]
        : []),
      panel.animate([{ opacity: 0 }, { opacity: 1 }], {
        duration: 200,
        delay: 60,
        fill: "backwards",
        easing: "ease",
      }),
    ];
  });

  useLayoutEffect(() => {
    if (!joinedThisTime || document.activeElement !== status.current) return;
    const frame = window.requestAnimationFrame(() => {
      if (document.activeElement === status.current) {
        joinedStatus.current?.focus({ preventScroll: true });
      }
    });
    return () => {
      window.cancelAnimationFrame(frame);
    };
  }, [joinedThisTime]);

  function later(key: string, delay: number, callback: () => void) {
    window.clearTimeout(timers.current.get(key));
    timers.current.set(
      key,
      window.setTimeout(() => {
        timers.current.delete(key);
        callback();
      }, delay),
    );
  }

  function changeView(next: Path, focus: FocusTarget | null = null) {
    heightBeforeChange.current =
      body.current?.getBoundingClientRect().height ?? null;
    motion.current.forEach((animation) => {
      animation.cancel();
    });
    focusTarget.current = focus;
    setPath(next);
  }

  function resetPath(next: Path, focus?: FocusTarget) {
    generation.current += 1;
    timers.current.forEach((timer) => {
      window.clearTimeout(timer);
    });
    timers.current.clear();
    setCopied({});
    setFeedback({});
    setTyping({});
    setPage(0);
    changeView(next, focus);
  }

  function selectTool(next: ToolId | null, focus?: FocusTarget) {
    if (next !== "claude-app" && next !== "claude-code" && next !== "codex")
      return;
    setTool(next);
    setJoinProgress({ signal: joined, tool: null, confirmed: false });
    resetPath(next === "claude-app" ? "app" : "code", focus);
  }

  function connectAnother() {
    setSkillOpen(false);
    setSkillDismissed(false);
    selectTool(tool === "claude-app" ? "claude-code" : "claude-app", "tool");
  }

  function reportPromptCopied() {
    setJoinProgress((prior) =>
      prior.tool === tool ? prior : { ...prior, tool },
    );
    onJoinPromptCopied?.(tool);
  }

  async function copyValue(key: CopyKey, value: string) {
    if (key === "prompt" && !ready) return;
    const currentGeneration = generation.current;
    const attempt = (attempts.current[key] ?? 0) + 1;
    const turningPage = narrow && page === 0;
    attempts.current[key] = attempt;
    let result: CopyResult = "copied";
    try {
      await navigator.clipboard.writeText(value);
    } catch {
      result = "failed";
    }
    if (
      currentGeneration !== generation.current ||
      attempts.current[key] !== attempt
    )
      return;

    const unseen =
      key === "command" ||
      key === "prompt" ||
      (key === "admin" && path === "waiting");
    setManual(
      result === "failed" && unseen
        ? {
            key,
            attempt,
            label:
              key === "prompt"
                ? "Join prompt to copy by hand"
                : "Text to copy by hand",
            value,
          }
        : undefined,
    );
    setFeedback((prior) => ({ ...prior, [key]: result }));
    later(`feedback-${key}`, 1600, () => {
      setFeedback((prior) => ({ ...prior, [key]: undefined }));
    });

    if (result === "failed") {
      failedCopies.current.set(key, value);
      return;
    }
    failedCopies.current.delete(key);
    applyCopied(key, attempt, turningPage);
  }

  function applyCopied(key: CopyKey, attempt: number, turningPage: boolean) {
    setCopied((prior) => ({ ...prior, [key]: true }));
    if (key === "name" || key === "address") {
      setPage(1);
      setTyping((prior) => ({
        ...prior,
        [key]: { revision: attempt, delay: turningPage ? 200 : 0 },
      }));
    }
    if (key === "admin" && path === "admin") {
      later("admin-step", 500, () => {
        setFeedback((prior) => ({ ...prior, admin: undefined }));
        changeView("waiting", "copy");
      });
    }
    if (key === "prompt") {
      window.clearTimeout(timers.current.get("admin-step"));
      timers.current.delete("admin-step");
      if (path === "connected") {
        reportPromptCopied();
      } else {
        later("show-connected", 450, () => {
          changeView("connected", "status");
          reportPromptCopied();
        });
      }
    }
  }

  const confirmManualCopy = useEffectEvent(() => {
    const words = (text: string) => text.replace(/\s+/gu, " ").trim();
    const selected = words(document.getSelection()?.toString() ?? "");
    if (!selected) return;
    for (const [key, value] of failedCopies.current) {
      if (words(value) !== selected) continue;
      failedCopies.current.delete(key);
      const attempt = (attempts.current[key] ?? 0) + 1;
      attempts.current[key] = attempt;
      setManual(undefined);
      setFeedback((prior) => ({ ...prior, [key]: "copied" }));
      later(`feedback-${key}`, 1600, () => {
        setFeedback((prior) => ({ ...prior, [key]: undefined }));
      });
      applyCopied(key, attempt, false);
    }
  });
  useEffect(() => {
    document.addEventListener("copy", confirmManualCopy);
    return () => {
      document.removeEventListener("copy", confirmManualCopy);
    };
  }, []);

  function dismissSkill() {
    setSkillDismissed(true);
    focusTarget.current = "prompt";
  }

  const pictures = (
    <>
      {narrow && (
        <div className={styles.pager}>
          <IconButton
            icon={ChevronLeft}
            label="Previous picture"
            size="sm"
            disabled={page === 0}
            focusableWhenDisabled
            onClick={() => {
              setPage(0);
            }}
          />
          <span className={styles.count} aria-live="polite">
            <LtrValue>{page + 1} of 2</LtrValue>
          </span>
          <IconButton
            icon={ChevronRight}
            label="Next picture"
            size="sm"
            disabled={page === 1}
            focusableWhenDisabled
            onClick={() => {
              setPage(1);
            }}
          />
        </div>
      )}
      <div className={styles.pictureViewport}>
        <div
          className={styles.pictures}
          data-second={narrow && page === 1 ? "" : undefined}
        >
          <SetupIllustration
            picture="connectors"
            inactive={narrow && page !== 0}
          />
          <SetupIllustration
            picture="add"
            inactive={narrow && page !== 1}
            name={connectorName}
            address={connectorAddress}
            typing={typing}
          />
        </div>
      </div>
      {narrow && (
        <div className={styles.dots} aria-hidden="true">
          <i data-current={page === 0 || undefined} />
          <i data-current={page === 1 || undefined} />
        </div>
      )}
    </>
  );

  let instructions: ReactNode;
  if (path === "app") {
    instructions = (
      <>
        {pictures}
        <div className={styles.fields}>
          <CopyField value={connectorName}>
            <CopyAction
              ref={firstCopy}
              aria-label="Copy connector name"
              size="sm"
              result={feedback.name}
              onClick={() => void copyValue("name", connectorName)}
            >
              Copy
            </CopyAction>
          </CopyField>
          <CopyField value={connectorAddress}>
            <CopyAction
              aria-label="Copy connector address"
              size="sm"
              result={feedback.address}
              onClick={() => void copyValue("address", connectorAddress)}
            >
              Copy
            </CopyAction>
          </CopyField>
        </div>
        <Link
          className={styles.inlineAction}
          render={<button className={styles.textButton} type="button" />}
          onClick={() => {
            resetPath("admin", "copy");
          }}
        >
          Can&apos;t add connectors? ›
        </Link>
      </>
    );
  } else if (path === "admin") {
    instructions = (
      <>
        <p>
          Your workspace admin adds connectors in Claude. Send them this link.
        </p>
        <CopyField value={adminLink}>
          <CopyAction
            ref={firstCopy}
            size="sm"
            result={feedback.admin}
            onClick={() => void copyValue("admin", adminLink)}
          >
            Copy link
          </CopyAction>
        </CopyField>
        <Link
          className={styles.inlineAction}
          render={<button className={styles.textButton} type="button" />}
          onClick={() => {
            resetPath("app", "copy");
          }}
        >
          I can add connectors ›
        </Link>
      </>
    );
  } else if (path === "waiting") {
    instructions = (
      <>
        <p className={styles.wait}>
          <Icon icon={Hourglass} />
          <span>
            <b>Waiting for your admin</b> · when it&apos;s added, choose Connect
            in Claude
          </span>
        </p>
        <SetupIllustration picture="admin" />
        <CopyAction
          className={styles.inlineAction}
          ref={firstCopy}
          size="sm"
          leadingIcon={Copy}
          result={feedback.admin}
          onClick={() => void copyValue("admin", adminLink)}
        >
          Copy link again
        </CopyAction>
      </>
    );
  } else if (path === "code" && tool !== "claude-app") {
    const command = commands[tool];
    instructions = (
      <>
        <div className={styles.actions}>
          <CopyAction
            leadingIcon={Copy}
            result={feedback.command}
            onClick={() => void copyValue("command", command)}
          >
            Copy the command
          </CopyAction>
          <span className={styles.subtle}>installs Lorebay&apos;s plugin</span>
        </div>
        <p className={styles.subtle}>
          Run it in a terminal, then restart {toolName}.
        </p>
        <Link className={styles.inlineAction} href={commandsHref}>
          Plugin commands ›
        </Link>
      </>
    );
  }

  const copyPrompt = (
    <CopyAction
      className={styles.prompt}
      ref={prompt}
      variant="primary"
      leadingIcon={Copy}
      disabled={!ready}
      focusableWhenDisabled
      aria-describedby={ready ? undefined : reasonId}
      result={feedback.prompt}
      onClick={() => void copyValue("prompt", joinPrompt)}
    >
      Copy the join prompt
    </CopyAction>
  );

  return (
    <Popover
      defaultOpen={defaultOpen}
      presentation={narrow ? "sheet" : "popover"}
    >
      <PopoverTrigger
        className={styles.trigger}
        render={<Button trailingIcon={ChevronDown} />}
      >
        Copy the join prompt
      </PopoverTrigger>
      <PopoverContent
        ref={content}
        className={styles.surface}
        align="end"
        sideOffset={6}
        keepMounted
        data-compact={narrow || undefined}
      >
        <header className={styles.header}>
          <PopoverTitle className={styles.title}>
            Copy the join prompt
          </PopoverTitle>
          <span className={styles.space}>{space}</span>
        </header>
        <div ref={body} className={styles.body}>
          {path === "connected" ? (
            <div className={styles.connected}>
              <div className={styles.statusLines}>
                <p
                  className={styles.statusLine}
                  ref={status}
                  tabIndex={-1}
                  aria-hidden={joinedThisTime || undefined}
                >
                  <Icon icon={Check} />
                  <b>{toolName} is connected</b>
                </p>
                <p
                  className={styles.statusLine}
                  ref={joinedStatus}
                  tabIndex={-1}
                  inert={!joinedThisTime}
                >
                  <Icon icon={Check} />
                  <span>
                    <b>
                      {agent} joined {space}
                    </b>{" "}
                    · <Link href={agentsHref}>Open My agents ›</Link>
                  </span>
                </p>
              </div>
              {tool === "claude-app" && (
                <div
                  className={styles.fold}
                  data-folded={skillDismissed || undefined}
                  inert={skillDismissed}
                  aria-hidden={skillDismissed || undefined}
                >
                  <div>
                    <div className={styles.lastRow}>
                      <Link
                        render={
                          <button className={styles.textButton} type="button" />
                        }
                        aria-expanded={skillOpen}
                        aria-controls={skillId}
                        onClick={() => {
                          setSkillOpen(!skillOpen);
                        }}
                      >
                        Last step: add Lorebay&apos;s skill ›
                      </Link>
                      <IconButton
                        className={styles.dismiss}
                        size="sm"
                        icon={X}
                        label="Dismiss the last step"
                        onClick={dismissSkill}
                      />
                    </div>
                    <div
                      className={styles.fold}
                      data-folded={!skillOpen || undefined}
                      id={skillId}
                      inert={!skillOpen}
                      aria-hidden={!skillOpen || undefined}
                    >
                      <div>
                        <div className={styles.skill}>
                          <SetupIllustration picture="skill" />
                          <div className={styles.actions}>
                            <Link href={skillHref}>
                              Get Lorebay&apos;s skill ›
                            </Link>
                            <Button size="sm" onClick={dismissSkill}>
                              Done
                            </Button>
                          </div>
                        </div>
                      </div>
                    </div>
                  </div>
                </div>
              )}
              <div className={styles.footer}>
                {copyPrompt}
                <Link
                  render={
                    <button className={styles.textButton} type="button" />
                  }
                  onClick={connectAnother}
                >
                  Connect another tool ›
                </Link>
              </div>
            </div>
          ) : (
            <ol className={styles.steps} role="list">
              <li className={styles.step}>
                <ToolPicker
                  variant={narrow ? "phone" : "step"}
                  available={availableTools}
                  value={tool}
                  onValueChange={selectTool}
                  connectAction={
                    <Link href={connectHref}>Connect a tool ›</Link>
                  }
                />
                <div className={styles.instructions}>{instructions}</div>
              </li>
              <li className={styles.step}>
                <div className={styles.stepHeading}>
                  <span className={styles.stepNumber} aria-hidden="true">
                    2
                  </span>
                  <p>Copy the join prompt</p>
                </div>
                <div className={styles.instructions}>
                  <p className={styles.subtle}>
                    {path === "waiting"
                      ? `Once Lorebay shows Connected, paste this into ${toolName}.`
                      : `Paste it into ${toolName}. Your agent joins ${space}.`}
                  </p>
                  <div className={styles.actions}>
                    {copyPrompt}
                    {!ready && (
                      <span className={styles.reason} id={reasonId}>
                        {reason}
                      </span>
                    )}
                  </div>
                </div>
              </li>
            </ol>
          )}
          <VisuallyHidden role="status">
            {joinedThisTime && path === "connected"
              ? `${agent} joined ${space}`
              : path === "connected"
                ? `${toolName} is connected`
                : Object.values(feedback).includes("copied")
                  ? stepDone
                    ? "Copied. Step 1 complete."
                    : "Copied."
                  : null}
          </VisuallyHidden>
          {!manual && Object.values(feedback).includes("failed") && (
            <p className={styles.copyError} role="status">
              Could not copy. Try again.
            </p>
          )}
          {manual && (
            <ManualCopy
              key={`${manual.key}:${String(manual.attempt)}`}
              value={manual.value}
              label={manual.label}
            />
          )}
        </div>
      </PopoverContent>
    </Popover>
  );
}
