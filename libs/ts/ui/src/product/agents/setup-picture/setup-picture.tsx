"use client";

import { useLocale, useTranslations } from "#translator";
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
import {
  IconButton,
  type IconButtonProps,
} from "../../../primitives/icon-button";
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
  illustrationWords,
  type ConnectorField,
  type ConnectorTyping,
} from "./setup-illustration";
import styles from "./setup-picture.module.css";

const toolNames = {
  "claude-app": "Claude",
  "claude-code": "Claude Code",
  codex: "Codex",
};

export type SetupPictureTool = keyof typeof toolNames;

const availableTools = ["claude-app", "claude-code", "codex"] as const;
const narrowQuery = "(max-width: 640px)";

type Path = "app" | "code" | "admin" | "waiting" | "connected";
type CopyKey = ConnectorField | "admin" | "message" | "prompt";
type CopyResult = "copied" | "failed";
type FocusTarget = "copy" | "tool" | "status" | "prompt";

export interface SetupPictureProps {
  space: string;
  agent: string;
  /** The tool connection values and prompt payload supplied by the screen. */
  connectorName: string;
  connectorAddress: string;
  adminLink: string;
  /** What a coding tool is pasted to connect itself. */
  messages: Record<Exclude<SetupPictureTool, "claude-app">, string>;
  joinPrompt: string;
  connectHref: string;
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
  const t = useTranslations();
  return (
    <Button
      {...props}
      successLabel={t("ui.agents.setupPicture.copied")}
      successful={result === "copied"}
    >
      {children}
    </Button>
  );
}

function CopyValue({
  value,
  label,
  result,
  ...props
}: Omit<IconButtonProps, "icon" | "label" | "value"> & {
  value: string;
  label: string;
  result?: CopyResult;
}) {
  const text = useRef<HTMLSpanElement>(null);
  useLayoutEffect(() => {
    // The clipboard refused, so the value is selected for copying by hand.
    if (result === "failed" && text.current)
      text.current.ownerDocument
        .getSelection()
        ?.selectAllChildren(text.current);
  }, [result]);
  return (
    <div className={styles.copyValue}>
      <span dir="ltr" ref={text}>
        {value}
      </span>
      <IconButton
        {...props}
        size="sm"
        icon={result === "copied" ? Check : Copy}
        label={label}
      />
    </div>
  );
}

export function SetupPicture({
  space,
  agent,
  connectorName,
  connectorAddress,
  adminLink,
  messages,
  joinPrompt,
  connectHref,
  skillHref,
  agentsHref,
  defaultOpen,
  initialTool = "claude-app",
  initialState,
  joined = false,
  onJoinPromptCopied,
}: SetupPictureProps) {
  const t = useTranslations();
  const locale = useLocale();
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
    (path === "code" && copied.message) ||
    (path === "admin" && copied.admin);
  const ready = path === "connected" || path === "waiting" || Boolean(stepDone);
  const reason =
    path === "code"
      ? t("ui.agents.setupPicture.copyMessageFirst")
      : path === "admin"
        ? t("ui.agents.setupPicture.copyAdminLinkFirst")
        : t("ui.agents.setupPicture.copyFieldsFirst");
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
      key === "message" ||
      key === "prompt" ||
      (key === "admin" && path === "waiting");
    setManual(
      result === "failed" && unseen
        ? {
            key,
            attempt,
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
            label={t("ui.agents.setupPicture.previousPicture")}
            size="sm"
            disabled={page === 0}
            focusableWhenDisabled
            onClick={() => {
              setPage(0);
            }}
          />
          <span className={styles.count} aria-live="polite">
            <bdi>
              {t("ui.agents.setupPicture.picturePage", { page: page + 1 })}
            </bdi>
          </span>
          <IconButton
            icon={ChevronRight}
            label={t("ui.agents.setupPicture.nextPicture")}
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
          <CopyValue
            ref={firstCopy}
            value={connectorName}
            label={t("ui.agents.setupPicture.copyName")}
            result={feedback.name}
            onClick={() => void copyValue("name", connectorName)}
          />
          <CopyValue
            value={connectorAddress}
            label={t("ui.agents.setupPicture.copyAddress")}
            result={feedback.address}
            onClick={() => void copyValue("address", connectorAddress)}
          />
        </div>
        <Link
          className={styles.inlineAction}
          render={<button className={styles.textButton} type="button" />}
          onClick={() => {
            resetPath("admin", "copy");
          }}
        >
          {t("ui.agents.setupPicture.cantAddConnectors")}
        </Link>
      </>
    );
  } else if (path === "admin") {
    instructions = (
      <>
        <p>{t("ui.agents.setupPicture.yourWorkspaceAdminAddsConnectors")}</p>
        <CopyValue
          ref={firstCopy}
          value={adminLink}
          label={t("ui.agents.setupPicture.copyLink")}
          result={feedback.admin}
          onClick={() => void copyValue("admin", adminLink)}
        />
        <Link
          className={styles.inlineAction}
          render={<button className={styles.textButton} type="button" />}
          onClick={() => {
            resetPath("app", "copy");
          }}
        >
          {t("ui.agents.setupPicture.iCanAddConnectors")}
        </Link>
      </>
    );
  } else if (path === "waiting") {
    instructions = (
      <>
        <p className={styles.wait}>
          <Icon icon={Hourglass} />
          <span>
            {t.rich("ui.agents.setupPicture.waiting", {
              status: (chunks) => <b>{chunks}</b>,
              connect: illustrationWords(locale).connect,
              app: toolNames["claude-app"],
            })}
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
          {t("ui.agents.setupPicture.copyLinkAgain")}
        </CopyAction>
      </>
    );
  } else if (path === "code" && tool !== "claude-app") {
    const message = messages[tool];
    instructions = (
      <>
        <div className={styles.actions}>
          <CopyAction
            leadingIcon={Copy}
            result={feedback.message}
            onClick={() => void copyValue("message", message)}
          >
            {t("ui.agents.setupPicture.copyTheMessage")}
          </CopyAction>
        </div>
        <p className={styles.subtle}>
          {t("ui.agents.setupPicture.paste", {
            tool: `\u2068${toolName}\u2069`,
          })}
        </p>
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
      {t("ui.agents.setupPicture.copyTheJoinPrompt")}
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
        {t("ui.agents.setupPicture.copyTheJoinPrompt")}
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
            {t("ui.agents.setupPicture.copyTheJoinPrompt")}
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
                  <b>
                    {t("ui.agents.setupPicture.connected", {
                      tool: `\u2068${toolName}\u2069`,
                    })}
                  </b>
                </p>
                <p
                  className={styles.statusLine}
                  ref={joinedStatus}
                  tabIndex={-1}
                  inert={!joinedThisTime}
                >
                  <Icon icon={Check} />
                  <span>
                    {t.rich("ui.agents.setupPicture.joinedWithLink", {
                      agent,
                      space,
                      name: (chunks) => <bdi>{chunks}</bdi>,
                      status: (chunks) => <b>{chunks}</b>,
                      agents: (chunks) => (
                        <Link href={agentsHref}>{chunks}</Link>
                      ),
                    })}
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
                        {t("ui.agents.setupPicture.lastStepAddLorebaysSkill", {
                          brand: t("brand"),
                        })}
                      </Link>
                      <IconButton
                        className={styles.dismiss}
                        size="sm"
                        icon={X}
                        label={t("ui.agents.setupPicture.dismissTheLastStep")}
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
                              {t("ui.agents.setupPicture.getLorebaysSkill", {
                                brand: t("brand"),
                              })}
                            </Link>
                            <Button size="sm" onClick={dismissSkill}>
                              {t("ui.agents.setupPicture.done")}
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
                  {t("ui.agents.setupPicture.connectAnotherTool")}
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
                    <Link href={connectHref}>
                      {t("ui.agents.setupPicture.connectATool")}
                    </Link>
                  }
                />
                <div className={styles.instructions}>{instructions}</div>
              </li>
              <li className={styles.step}>
                <div className={styles.stepHeading}>
                  <span className={styles.stepNumber} aria-hidden="true">
                    2
                  </span>
                  <p>{t("ui.agents.setupPicture.copyTheJoinPrompt")}</p>
                </div>
                <div className={styles.instructions}>
                  <p className={styles.subtle}>
                    {path === "waiting"
                      ? t("ui.agents.setupPicture.pasteWhenConnected", {
                          brand: t("brand"),
                          tool: `\u2068${toolName}\u2069`,
                        })
                      : t("ui.agents.setupPicture.pasteToJoin", {
                          tool: `\u2068${toolName}\u2069`,
                          space: `\u2068${space}\u2069`,
                        })}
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
              ? t("ui.agents.setupPicture.joined", {
                  agent: `\u2068${agent}\u2069`,
                  space: `\u2068${space}\u2069`,
                })
              : path === "connected"
                ? t("ui.agents.setupPicture.connected", {
                    tool: `\u2068${toolName}\u2069`,
                  })
                : Object.values(feedback).includes("copied")
                  ? stepDone
                    ? t("ui.agents.setupPicture.firstComplete")
                    : t("ui.agents.setupPicture.copiedAnnouncement")
                  : null}
          </VisuallyHidden>
          {!manual && Object.values(feedback).includes("failed") && (
            <p className={styles.copyError} role="status">
              {t("ui.agents.setupPicture.couldNotCopyTryAgain")}
            </p>
          )}
          {manual && (
            <ManualCopy
              key={`${manual.key}:${String(manual.attempt)}`}
              value={manual.value}
              label={
                manual.key === "prompt"
                  ? t("ui.agents.setupPicture.manualPrompt")
                  : t("ui.agents.setupPicture.manualText")
              }
            />
          )}
        </div>
      </PopoverContent>
    </Popover>
  );
}
