"use client";

import { personFirstName, personInitials } from "../../shared/person-initials";
import { useTranslations } from "#translator";
import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import { ChevronDown, MessageSquare, PencilLine } from "lucide-react";
import {
  useEffect,
  useEffectEvent,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
  type RefObject,
} from "react";
import { ToolBadge } from "../../../brand/vendor-mark";
import { useFormats } from "../../../format";
import { Icon } from "../../../icon";
import { PhoneSheet, PhoneSheetContent } from "../../../patterns/phone-sheet";
import { Button } from "../../../primitives/button";
import { DialogFooter } from "../../../primitives/dialog";
import { Input } from "../../../primitives/input";
import { isolateValues } from "../../../primitives/ltr-value";
import { Kbd } from "../../../primitives/kbd";
import { Textarea } from "../../../primitives/textarea";
import { Tile } from "../../../primitives/tile";
import { VisuallyHidden } from "../../../primitives/visually-hidden";
import { partClassName } from "../../../styles/part-class-name";
import { StatusLabel, type StatusLabelValue } from "../../shared/status-label";
import { RequestRowHeld } from "../request-row/request-row-held";
import styles from "./answer-options.module.css";

const holdMilliseconds = 10_000;
const maxVisibleOptions = 4;
const answered = { object: "request", state: "answered" } as const;

const tones = { 1: "tint-1", 2: "tint-2", 3: "tint-3" } as const;

export type AnswerOption = {
  id: string;
  label: string;
  recommended?: boolean;
  /** Marks the write-in option that opens the answer editor. */
  own?: true;
  editor?: { placeholder: string; submitLabel: string };
  outcome?: {
    verb: string;
    subject?: string;
    status: Extract<StatusLabelValue, { object: "request" | "review" }>;
  };
};

export type AnswerPick = {
  option: AnswerOption;
  text?: string;
  keyboard: boolean;
};

export type AnswerOptionsInitialState =
  | { kind: "editor"; option: AnswerOption }
  | { kind: "held"; pick: AnswerPick }
  | { kind: "recorded"; pick: AnswerPick; time: string };

type HeldAnswer = Extract<AnswerOptionsInitialState, { kind: "held" }> & {
  until: number;
};

function holdAnswer(pick: AnswerPick): HeldAnswer {
  return { kind: "held", pick, until: Date.now() + holdMilliseconds };
}

function remainingHold(answer: HeldAnswer) {
  return answer.until - Date.now();
}

type AnswerState =
  | { kind: "idle" }
  | { kind: "editor"; option: AnswerOption; keyboard?: boolean }
  | HeldAnswer
  | { kind: "recorded"; pick: AnswerPick; time: string; animate?: boolean }
  | { kind: "lost"; pick?: AnswerPick };

export type AnswerOptionsLabels = {
  answered: string;
  ownAnswerPlaceholder: (asker?: string) => string;
  ownAnswerSubmit: string;
  /** `answer` reads like "Answered Refund $640". */
  recorded: (answer: string, time: string) => string;
  alreadyAnswered: (time: string) => string;
  notRecorded: (picked: string) => string;
  nothingLeft: string;
  undo: string;
  undoHint: string;
  undone: string;
};

export type AnswerOptionsProps = Omit<PartProps<"div">, "children"> & {
  options: readonly AnswerOption[];
  variant?: "inline" | "stacked";
  layout?: "phone" | "compact";
  asker?:
    | string
    | {
        name: string;
        bareName?: string;
        tint?: 1 | 2 | 3;
        harness?: string | { harness?: string };
      };
  disabled?: boolean;
  shortcuts?: boolean;
  canSendWrittenAnswer?: boolean;
  showKeys?: boolean;
  /** On phones, pin the recommended answer, open More answers in a sheet, and place See details below. */
  phoneSummary?: boolean;
  sheetTitle?: string;
  detailsTrigger?: ReactNode;
  moreAnswersLabel?: string;
  /** Extend shortcuts to controls in the containing request row or card. */
  scopeRef?: RefObject<HTMLElement | null>;
  /** Read on mount. Key AnswerOptions by request when switching to a different request. */
  initialState?: AnswerOptionsInitialState;
  draft?: string;
  onDraftChange?: (text: string) => void;
  /** Called instead of collapsing the write-in editor when cancelling a free-text question. */
  onCancelEditor?: () => void;
  keepOpenOnPick?: boolean;
  alreadyAnswered?: { answer: string; time: string; picked?: string };
  labels?: Partial<AnswerOptionsLabels>;
} & (
    | {
        onPick?: never;
        /** Records a written answer immediately, or a pick after its Undo window. */
        onRecord?: (pick: AnswerPick) => void;
      }
    | {
        /** Hands the choice to a host that owns recording and the Undo window. */
        onPick: (pick: AnswerPick) => void;
        onRecord?: never;
      }
  );

function getEditor(
  option: AnswerOption,
  labels: AnswerOptionsLabels,
  asker?: string,
) {
  return (
    option.editor ??
    (option.own
      ? {
          placeholder: labels.ownAnswerPlaceholder(asker),
          submitLabel: labels.ownAnswerSubmit,
        }
      : null)
  );
}

function answerCopy({ option, text }: AnswerPick, labels: AnswerOptionsLabels) {
  const verb = option.outcome?.verb ?? labels.answered;
  const subject = option.outcome
    ? option.outcome.subject
    : text
      ? `“${text}”`
      : option.label;
  const reason = option.outcome && text ? ` · “${text}”` : "";
  return { verb, subject, reason };
}

function spokenAnswer(pick: AnswerPick, labels: AnswerOptionsLabels) {
  const { verb, subject, reason } = answerCopy(pick, labels);
  return `${verb}${subject ? ` ${subject}` : ""}${reason}`;
}

export function AnswerOptions({
  options,
  variant = "inline",
  layout,
  asker,
  disabled = false,
  shortcuts = false,
  canSendWrittenAnswer = true,
  showKeys = false,
  phoneSummary = false,
  sheetTitle,
  detailsTrigger,
  moreAnswersLabel,
  scopeRef,
  initialState,
  draft,
  onDraftChange,
  onCancelEditor,
  keepOpenOnPick = false,
  alreadyAnswered,
  onPick,
  onRecord,
  labels: labelOverrides,
  className,
  render,
  ...props
}: AnswerOptionsProps) {
  const t = useTranslations();
  const writeOnly = options.length === 1 && options[0]?.own === true;
  const labels: AnswerOptionsLabels = {
    answered: t("ui.requests.answerOptions.answered"),
    ownAnswerPlaceholder: (asker) =>
      writeOnly
        ? t("ui.requests.answerOptions.writeAnswerPlaceholder")
        : asker
          ? t("ui.requests.answerOptions.ownAnswerPlaceholder", { asker })
          : t("ui.requests.answerOptions.ownAnswerPlaceholderFallback"),
    ownAnswerSubmit: t("ui.requests.answerOptions.ownAnswerSubmit"),
    recorded: (answer, time) =>
      t("ui.requests.answerOptions.recorded", {
        answer: answer.charAt(0).toLowerCase() + answer.slice(1),
        time,
      }),
    alreadyAnswered: (time) =>
      t("ui.requests.answerOptions.alreadyAnswered", { time }),
    notRecorded: (picked) =>
      t("ui.requests.answerOptions.notRecorded", { picked }),
    nothingLeft: t("ui.requests.answerOptions.nothingLeft"),
    undo: t("ui.requests.answerOptions.undo"),
    undoHint: t("ui.requests.answerOptions.undoHint"),
    undone: t("ui.requests.answerOptions.undone"),
    ...labelOverrides,
  };
  const ownLabel = t(
    writeOnly
      ? "ui.requests.answerOptions.writeAnswer"
      : "ui.requests.answerOptions.ownAnswer",
  );
  const { time } = useFormats();
  const name = typeof asker === "string" ? asker : asker?.name;
  const bareName =
    typeof asker === "string" ? asker : (asker?.bareName ?? name);
  const shortName = personFirstName(bareName ?? name ?? "") || name;
  const tint = typeof asker === "string" ? 1 : (asker?.tint ?? 1);
  const harness =
    typeof asker === "string"
      ? undefined
      : typeof asker?.harness === "string"
        ? asker.harness
        : asker?.harness?.harness;
  const recommended = options.find(
    (option) => option.recommended && !option.own,
  );
  const ordered = recommended
    ? [recommended, ...options.filter((option) => option !== recommended)]
    : options;
  const choices =
    variant === "stacked"
      ? [
          ...ordered.filter((option) => !option.own),
          ...ordered.filter((option) => option.own),
        ]
      : ordered;
  const [state, setState] = useState<AnswerState>(() =>
    initialState?.kind === "held"
      ? holdAnswer(initialState.pick)
      : (initialState ?? { kind: "idle" }),
  );
  const [internalText, setInternalText] = useState(draft ?? "");
  const text = draft ?? internalText;
  function setText(next: string) {
    if (draft === undefined) setInternalText(next);
    onDraftChange?.(next);
  }
  const [announcement, setAnnouncement] = useState("");
  const [expanded, setExpanded] = useState(false);
  const [sheetOpen, setSheetOpen] = useState(false);
  const moreTrigger = useRef<HTMLButtonElement>(null);
  const root = useRef<HTMLDivElement>(null);
  const hadFocus = useRef(false);
  const undoButton = useRef<HTMLButtonElement>(null);
  const activeHold = useRef<HeldAnswer>(undefined);

  if (alreadyAnswered && state.kind !== "lost") {
    setState({
      kind: "lost",
      pick: state.kind === "held" ? state.pick : undefined,
    });
    setAnnouncement("");
  } else if (!alreadyAnswered && state.kind === "lost") {
    setState({ kind: "idle" });
  }

  const focusTarget = useRef<
    | { option: string; restoreWithin?: HTMLDivElement }
    | "editor"
    | "undo"
    | "result"
  >(undefined);

  function commitAnswer(pick: AnswerPick) {
    setState({
      kind: "recorded",
      pick,
      time: time(new Date()),
      animate: true,
    });
    setAnnouncement("");
    onRecord?.(pick);
  }

  function choose(option: AnswerOption, keyboard: boolean, text?: string) {
    if (onPick) {
      const surface = root.current;
      const keepEditor = state.kind === "editor" && keepOpenOnPick;
      if (
        state.kind === "editor" &&
        !keepEditor &&
        surface?.contains(surface.ownerDocument.activeElement)
      ) {
        focusTarget.current = { option: option.id, restoreWithin: surface };
      }
      if (!keepEditor) setState({ kind: "idle" });
      onPick({ option, keyboard, text });
      return;
    }

    const pick = { option, keyboard, text };
    if (text !== undefined) {
      focusTarget.current = "result";
      commitAnswer(pick);
      return;
    }
    const answer = holdAnswer(pick);
    activeHold.current = answer;
    focusTarget.current = "undo";
    setState(answer);
    const outcome = option.outcome;
    setAnnouncement(
      outcome
        ? t("ui.requests.answerOptions.heldOutcome", {
            verb: outcome.verb,
            hasSubject: outcome.subject ? "yes" : "no",
            subject: outcome.subject ?? "",
            undoHint: labels.undoHint,
          })
        : t("ui.requests.answerOptions.heldAnswered", {
            answer: option.label,
            undoHint: labels.undoHint,
          }),
    );
  }

  function openOption(option: AnswerOption, keyboard: boolean) {
    if (getEditor(option, labels, name)) {
      focusTarget.current = "editor";
      if (!keepOpenOnPick && draft === undefined) setText("");
      setState({ kind: "editor", option, keyboard });
    } else {
      choose(option, keyboard);
    }
  }

  function restoreOptions(option: AnswerOption, isUndo = false) {
    focusTarget.current = { option: option.id };
    if (!isUndo) setText("");
    setState({ kind: "idle" });
    setAnnouncement(isUndo ? labels.undone : "");
  }

  const handleShortcut = useEffectEvent((event: KeyboardEvent) => {
    if (
      alreadyAnswered ||
      disabled ||
      state.kind !== "idle" ||
      event.defaultPrevented ||
      event.repeat ||
      event.isComposing ||
      event.altKey ||
      event.ctrlKey ||
      event.metaKey ||
      !/^[1-4]$/.test(event.key) ||
      !(event.target instanceof HTMLElement) ||
      event.target.isContentEditable ||
      event.target.closest(
        "input, textarea, select, [role=textbox], [role=menu], [role=listbox]",
      )
    ) {
      return;
    }
    const index = Number(event.key) - 1;
    const button = root.current?.querySelectorAll<HTMLButtonElement>(
      "[data-answer-option]",
    )[index];
    if (!button || button.disabled) return;
    const optionId = button.dataset.answerOption;
    const option = choices.find((item) => item.id === optionId);
    if (!option) return;
    event.preventDefault();
    openOption(option, true);
  });

  useEffect(() => {
    if (!shortcuts) return;
    const scope = scopeRef?.current ?? root.current;
    if (!scope) return;

    const onKeyDown = (event: KeyboardEvent) => {
      const active = scope.ownerDocument.activeElement;
      if (!(active instanceof HTMLElement)) return;
      const inPane = Boolean(active.closest("[data-request-pane]"));
      const inSelectedRow = Boolean(
        active.closest(
          '[data-queue-row][aria-pressed="true"], [data-all-row][aria-pressed="true"]',
        ),
      );
      if (
        (inPane || inSelectedRow || root.current?.contains(active)) &&
        scope.contains(active) &&
        root.current?.isConnected &&
        !root.current.closest("[inert]")
      ) {
        handleShortcut(event);
      }
    };

    scope.addEventListener("keydown", onKeyDown);
    return () => {
      scope.removeEventListener("keydown", onKeyDown);
    };
  }, [scopeRef, shortcuts]);

  function record(answer: HeldAnswer) {
    if (activeHold.current !== answer || alreadyAnswered || onPick) return;
    activeHold.current = undefined;
    if (undoButton.current?.matches(":focus")) {
      focusTarget.current = "result";
    }
    commitAnswer(answer.pick);
  }

  function undo(answer: HeldAnswer) {
    if (activeHold.current !== answer) return;
    if (!onPick && remainingHold(answer) <= 0) {
      record(answer);
      return;
    }
    activeHold.current = undefined;
    restoreOptions(answer.pick.option, true);
  }

  const recordFromTimer = useEffectEvent(record);

  useLayoutEffect(() => {
    if (alreadyAnswered || state.kind !== "held") {
      activeHold.current = undefined;
      return;
    }
    activeHold.current = state;
    if (onPick) return;

    const hold = state;
    let timer: ReturnType<typeof setTimeout>;
    let cancelled = false;
    function waitForDeadline() {
      if (cancelled || activeHold.current !== hold) return;
      const remaining = remainingHold(hold);
      if (remaining <= 0) recordFromTimer(hold);
      else timer = setTimeout(waitForDeadline, Math.ceil(remaining));
    }
    waitForDeadline();
    return () => {
      cancelled = true;
      clearTimeout(timer);
    };
  }, [alreadyAnswered, onPick, state]);

  useLayoutEffect(() => {
    const target =
      alreadyAnswered && hadFocus.current ? "result" : focusTarget.current;
    const surface = root.current;
    if (!target || !surface) return;

    focusTarget.current = undefined;
    if (
      typeof target !== "string" &&
      target.restoreWithin &&
      (surface !== target.restoreWithin ||
        !surface.isConnected ||
        surface.closest("[inert], [hidden], [aria-hidden='true']") ||
        !surface.getClientRects().length ||
        surface.ownerDocument.activeElement !== surface.ownerDocument.body)
    ) {
      return;
    }

    const element =
      target === "undo"
        ? undoButton.current
        : typeof target === "string"
          ? surface.querySelector<HTMLElement>(`[data-answer-${target}]`)
          : Array.from(
              surface.querySelectorAll<HTMLElement>("[data-answer-option]"),
            ).find((button) => button.dataset.answerOption === target.option);
    element?.focus({ preventScroll: true });
  }, [state, alreadyAnswered]);

  function renderOption(option: AnswerOption, index: number) {
    const key =
      shortcuts && index < maxVisibleOptions ? String(index + 1) : undefined;
    const isOwn = Boolean(option.own);
    const stacked = variant === "stacked";
    const primary = stacked ? option === recommended : index === 0;
    return (
      <Button
        key={option.id}
        size="md"
        variant={isOwn ? "ghost" : primary ? "primary" : "secondary"}
        className={styles.option}
        data-answer-option={option.id}
        data-own={isOwn || undefined}
        disabled={disabled}
        focusableWhenDisabled
        aria-keyshortcuts={disabled ? undefined : key}
        onClick={(event) => {
          openOption(option, event.detail === 0);
        }}
      >
        {key && (
          <Kbd className={styles.shortcut} aria-hidden="true">
            {key}
          </Kbd>
        )}
        {stacked ? (
          <span className={styles.answerRow}>
            <span className={styles.answerWords} dir="auto">
              {isolateValues(isOwn ? ownLabel : option.label)}
            </span>{" "}
            {primary && shortName && (
              <span className={styles.recommends}>
                <span className={styles.recommendsMark} aria-hidden="true">
                  <Tile
                    size="xs"
                    className={styles.recommendsTile}
                    letter={personInitials(shortName, 1)}
                    tone={tones[tint]}
                  />
                  {harness && (
                    <ToolBadge
                      vendor={harness}
                      className={styles.recommendsBadge}
                      glyphClassName={styles.recommendsGlyph}
                    />
                  )}
                </span>
                <span>
                  {t.rich("ui.requests.answerOptions.agentRecommends", {
                    name: shortName,
                    v: (value) => <bdi>{value}</bdi>,
                    word: (chunks) => (
                      <span className={styles.recommendsWord}>{chunks}</span>
                    ),
                  })}
                </span>
              </span>
            )}
            {isOwn && <Icon icon={PencilLine} className={styles.answerIcon} />}
          </span>
        ) : (
          <span dir="auto">
            {isolateValues(isOwn ? ownLabel : option.label)}
          </span>
        )}
      </Button>
    );
  }

  function editorKeys(
    event: React.KeyboardEvent<HTMLInputElement | HTMLTextAreaElement>,
    option: AnswerOption,
  ) {
    if (event.key === "Escape" && !event.nativeEvent.isComposing) {
      event.preventDefault();
      event.stopPropagation();
      restoreOptions(option);
      return;
    }
    if (
      event.key === "Enter" &&
      event.currentTarget instanceof HTMLTextAreaElement &&
      !event.shiftKey &&
      !event.ctrlKey &&
      !event.altKey &&
      !event.metaKey &&
      !event.nativeEvent.isComposing
    ) {
      event.preventDefault();
      event.currentTarget.form?.requestSubmit();
    }
  }

  let content;
  if (alreadyAnswered) {
    const {
      answer,
      time,
      picked = state.kind === "lost"
        ? state.pick?.text || state.pick?.option.label
        : undefined,
    } = alreadyAnswered;
    content = (
      <div
        className={styles.lost}
        data-answer-result=""
        role="status"
        tabIndex={-1}
      >
        <Icon icon={MessageSquare} />
        <div>
          <p className={styles.lostTitle}>{labels.alreadyAnswered(time)}</p>
          <p className={styles.meta} dir="auto">
            <bdi>“{isolateValues(answer)}”</bdi> ·{" "}
            {picked
              ? isolateValues(labels.notRecorded(picked))
              : labels.nothingLeft}
          </p>
        </div>
      </div>
    );
  } else if (state.kind === "recorded") {
    const { option, text: written } = state.pick;
    const outcome = option.outcome;
    const recordedText = labelOverrides?.recorded
      ? labelOverrides.recorded(spokenAnswer(state.pick, labels), state.time)
      : outcome
        ? t("ui.requests.answerOptions.recordedOutcome", {
            verb: outcome.verb.charAt(0).toLowerCase() + outcome.verb.slice(1),
            hasSubject: outcome.subject ? "yes" : "no",
            subject: outcome.subject ?? "",
            hasReason: written ? "yes" : "no",
            reason: written ?? "",
            time: state.time,
          })
        : t("ui.requests.answerOptions.recordedAnswered", {
            quoted: written ? "yes" : "no",
            answer: written || option.label,
            time: state.time,
          });
    content = (
      <div
        className={styles.recorded}
        data-answer-result=""
        data-enter={state.animate || undefined}
        role="status"
        tabIndex={-1}
      >
        <StatusLabel {...(outcome?.status ?? answered)} />
        <span className={styles.meta} dir="auto">
          {isolateValues(recordedText)}
        </span>
      </div>
    );
  } else if (state.kind === "held") {
    const { verb, subject, reason } = answerCopy(state.pick, labels);
    content = (
      <RequestRowHeld
        className={styles.held}
        data-enter={!state.pick.keyboard || undefined}
        variant="line"
        verb={subject ? verb : `${verb}${reason}`}
        detail={subject && <bdi>{isolateValues(`${subject}${reason}`)}</bdi>}
        until={state.until}
        undoRef={undoButton}
        undoLabel={labels.undo}
        undoHint={labels.undoHint}
        onUndo={() => {
          undo(state);
        }}
      />
    );
  } else if (state.kind === "editor") {
    const { option, keyboard } = state;
    const editor = getEditor(option, labels, name);
    if (editor) {
      const stackedOwn = variant === "stacked" && Boolean(option.own);
      content = (
        <form
          noValidate
          className={styles.editor}
          data-own-editor={stackedOwn || undefined}
          data-enter={keyboard === false || undefined}
          onSubmit={(event) => {
            event.preventDefault();
            if (canSendWrittenAnswer && !disabled && text.trim()) {
              choose(
                option,
                event.currentTarget.ownerDocument.activeElement ===
                  root.current?.querySelector("[data-answer-editor]"),
                text.trim(),
              );
            }
          }}
        >
          {stackedOwn ? (
            <label className={styles.editorLabel}>
              {ownLabel}
              <Textarea
                data-answer-editor=""
                placeholder={editor.placeholder}
                disabled={disabled}
                value={text}
                onChange={(event) => {
                  setText(event.currentTarget.value);
                }}
                onKeyDown={(event) => {
                  editorKeys(event, option);
                }}
                rows={3}
                aria-required
              />
            </label>
          ) : (
            <Input
              dir="auto"
              className={styles.input}
              data-answer-editor=""
              aria-label={editor.placeholder}
              placeholder={editor.placeholder}
              autoComplete="off"
              enterKeyHint="send"
              disabled={disabled}
              value={text}
              onValueChange={setText}
              onKeyDown={(event) => {
                editorKeys(event, option);
              }}
            />
          )}
          {stackedOwn ? (
            <div className={styles.editorRow}>
              <DialogFooter
                className={styles.editorActions}
                data-ends-as-dialog=""
              >
                <Button
                  variant="ghost"
                  onClick={() => {
                    if (onCancelEditor) {
                      onCancelEditor();
                      return;
                    }
                    restoreOptions(option);
                  }}
                >
                  {t("ui.requests.answerOptions.cancel")}
                </Button>
                <Button
                  type="submit"
                  variant="primary"
                  disabled={disabled || !canSendWrittenAnswer || !text.trim()}
                >
                  {editor.submitLabel}
                </Button>
              </DialogFooter>
            </div>
          ) : (
            <Button
              className={styles.submit}
              type="submit"
              variant="primary"
              size={variant === "inline" ? "md" : "touch"}
              disabled={disabled || !canSendWrittenAnswer || !text.trim()}
            >
              {editor.submitLabel}
            </Button>
          )}
        </form>
      );
    }
  } else {
    const supplied = choices.filter((option) => !option.own);
    const ownChoice = choices.filter((option) => option.own);
    const primaryOption = recommended ?? supplied[0];
    const onlyOtherOption =
      supplied.length === 2 && ownChoice.length === 0
        ? supplied.find((option) => option !== primaryOption)
        : undefined;
    const hasMoreForSheet =
      phoneSummary && variant === "stacked" && supplied.length > 0;
    if (hasMoreForSheet && primaryOption) {
      content = (
        <div className={styles.phoneSummary}>
          {recommended && shortName && (
            <div className={styles.phoneRecommends}>
              <span className={styles.recommendsMark} aria-hidden="true">
                <Tile
                  size="xs"
                  className={styles.recommendsTile}
                  letter={personInitials(shortName, 1)}
                  tone={tones[tint]}
                />
                {harness && (
                  <ToolBadge
                    vendor={harness}
                    className={styles.recommendsBadge}
                    glyphClassName={styles.recommendsGlyph}
                  />
                )}
              </span>
              <span>
                {t.rich("ui.requests.answerOptions.agentRecommends", {
                  name: shortName,
                  v: (value) => <bdi>{value}</bdi>,
                  word: (chunks) => (
                    <span className={styles.recommendsWord}>{chunks}</span>
                  ),
                })}
              </span>
            </div>
          )}
          <Button
            size="touch"
            variant="primary"
            className={styles.phonePrimary}
            data-answer-option={primaryOption.id}
            disabled={disabled}
            onClick={(event) => {
              openOption(primaryOption, event.detail === 0);
            }}
          >
            {isolateValues(primaryOption.label)}
          </Button>
          {onlyOtherOption ? (
            <Button
              size="touch"
              variant="secondary"
              className={styles.phoneMore}
              data-answer-option={onlyOtherOption.id}
              disabled={disabled}
              onClick={(event) => {
                openOption(onlyOtherOption, event.detail === 0);
              }}
            >
              {isolateValues(onlyOtherOption.label)}
            </Button>
          ) : supplied.length > 1 || ownChoice.length > 0 ? (
            <Button
              ref={moreTrigger}
              size="touch"
              variant="secondary"
              className={styles.phoneMore}
              disabled={disabled}
              onClick={() => {
                setSheetOpen(true);
              }}
            >
              {moreAnswersLabel ?? t("ui.requests.requestPane.moreAnswers")}
            </Button>
          ) : null}
          {detailsTrigger && (
            <div className={styles.phoneDetailsTrigger}>{detailsTrigger}</div>
          )}
          <PhoneSheet
            open={sheetOpen}
            onOpenChange={(next) => {
              setSheetOpen(next);
            }}
          >
            <PhoneSheetContent
              variant="question"
              title={sheetTitle ?? t("ui.requests.requestPane.moreAnswers")}
              finalFocus={() => moreTrigger.current}
            >
              <div className={styles.sheetOptions}>
                {supplied.map((option) => {
                  const isRec = option === recommended;
                  return (
                    <Button
                      key={option.id}
                      size="md"
                      variant={isRec ? "primary" : "secondary"}
                      className={styles.option}
                      data-answer-option={option.id}
                      disabled={disabled}
                      onClick={(event) => {
                        setSheetOpen(false);
                        openOption(option, event.detail === 0);
                      }}
                    >
                      <span className={styles.answerRow}>
                        <span className={styles.answerWords} dir="auto">
                          {isolateValues(option.label)}
                        </span>
                        {isRec && shortName && (
                          <span className={styles.recommends}>
                            <Tile
                              size="xs"
                              className={styles.recommendsTile}
                              letter={personInitials(shortName, 1)}
                              tone={tones[tint]}
                            />
                            <span>
                              {t.rich(
                                "ui.requests.answerOptions.agentRecommends",
                                {
                                  name: shortName,
                                  v: (value) => <bdi>{value}</bdi>,
                                  word: (chunks) => (
                                    <span className={styles.recommendsWord}>
                                      {chunks}
                                    </span>
                                  ),
                                },
                              )}
                            </span>
                          </span>
                        )}
                      </span>
                    </Button>
                  );
                })}
              </div>
              {ownChoice.length > 0 && (
                <div className={styles.sheetFooter}>
                  {ownChoice.map((option) => (
                    <Button
                      key={option.id}
                      size="touch"
                      variant="ghost"
                      className={styles.sheetOwn}
                      leadingIcon={PencilLine}
                      disabled={disabled}
                      onClick={(event) => {
                        setSheetOpen(false);
                        openOption(option, event.detail === 0);
                      }}
                    >
                      {ownLabel}
                    </Button>
                  ))}
                </div>
              )}
            </PhoneSheetContent>
          </PhoneSheet>
        </div>
      );
    } else {
      const canFold =
        variant === "stacked" &&
        !expanded &&
        supplied.length > maxVisibleOptions;
      const shownSupplied = canFold
        ? supplied.slice(0, maxVisibleOptions)
        : supplied;
      const hiddenCount = supplied.length - shownSupplied.length;
      content = (
        <div className={styles.choices} data-expanded={expanded || undefined}>
          {shownSupplied.map(renderOption)}
          {canFold && hiddenCount > 0 && (
            <Button
              type="button"
              variant="ghost"
              size="md"
              className={styles.showMore}
              onClick={(event) => {
                const keyboard = event.detail === 0;
                setExpanded(true);
                if (keyboard) {
                  requestAnimationFrame(() => {
                    const buttons =
                      root.current?.querySelectorAll<HTMLButtonElement>(
                        "[data-answer-option]",
                      );
                    Array.from(buttons ?? [])
                      .at(maxVisibleOptions)
                      ?.focus();
                  });
                }
              }}
            >
              <span className={styles.answerRow}>
                <span className={styles.answerWords}>
                  {t("ui.requests.answerOptions.showMoreAnswers", {
                    count: hiddenCount,
                  })}
                </span>
                <Icon
                  icon={ChevronDown}
                  size="sm"
                  className={styles.answerIcon}
                />
              </span>
            </Button>
          )}
          {ownChoice.map((option, index) =>
            renderOption(option, shownSupplied.length + index),
          )}
        </div>
      );
    }
  }

  return renderElement(
    "div",
    mergeProps(
      {
        className: partClassName(styles.root, className),
        "data-variant": variant,
        "data-layout": variant === "stacked" ? layout : undefined,
        "data-show-keys": (shortcuts && showKeys) || undefined,
        children: (
          <div
            ref={root}
            onFocus={() => {
              hadFocus.current = true;
            }}
            onBlur={(event) => {
              if (!event.currentTarget.contains(event.relatedTarget)) {
                hadFocus.current = false;
              }
            }}
          >
            {content}
            <VisuallyHidden role="status">
              {alreadyAnswered ? "" : announcement}
            </VisuallyHidden>
          </div>
        ),
      },
      props,
    ),
    render,
  );
}
