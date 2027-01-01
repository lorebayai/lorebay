"use client";

import { personFirstName } from "../../shared/person-initials";
import { useTranslations } from "#translator";
import { Textarea } from "@ui-sdk/react/textarea";
import { Lock, MessageSquare, Send, X } from "lucide-react";
import {
  useLayoutEffect,
  useRef,
  useState,
  useSyncExternalStore,
  type ReactNode,
} from "react";
import { Icon } from "../../../icon";
import {
  PhoneSheet,
  PhoneSheetContent,
  PhoneSheetTrigger,
} from "../../../patterns/phone-sheet";
import { Button } from "../../../primitives/button";
import { DrawerClose } from "../../../primitives/drawer";
import { IconButton } from "../../../primitives/icon-button";
import { Link } from "../../../primitives/link";
import {
  Popover,
  PopoverClose,
  PopoverContent,
  PopoverTitle,
  PopoverTrigger,
} from "../../../primitives/popover";
import { Spinner } from "../../../primitives/spinner";
import { VisuallyHidden } from "../../../primitives/visually-hidden";
import { AgentMark, type AgentMarkProps } from "../../shared/agent-mark";
import {
  ReceiptStatus,
  type ReceiptLabels,
  type ReceiptTime,
  type SuggestionReceipt,
} from "../receipt-row";
import styles from "./suggest-composer.module.css";

const kinds = [
  ["first", "ui.compositions.suggestComposer.kindFirst"],
  ["reorder", "ui.compositions.suggestComposer.kindReorder"],
  ["add", "ui.compositions.suggestComposer.kindAdd"],
  ["drop", "ui.compositions.suggestComposer.kindDrop"],
  ["change", "ui.compositions.suggestComposer.kindChange"],
] as const;

export type SuggestionKind = (typeof kinds)[number][0];

export type SuggestComposerLabels = {
  suggest: string;
  suggestTo: string;
  suggestAgain: string;
  close: string;
  cancel: string;
  done: string;
  field: string;
  placeholder: (agent: string) => string;
  nextCall: (agent: string) => string;
  sent: (time: string) => string;
  sendFailed: string;
  withdrawFailed: string;
  /** `decider` is the goal owner's first name, or `null` when the viewer decides. */
  goalChange: (agent: string, decider: string | null) => string;
  on: string;
  kinds: string;
  send: string;
  sending: string;
};

export type SuggestionSubmission = {
  contextId: string;
  agentId: string;
  text: string;
  kind: SuggestionKind | null;
  anchorIds: readonly string[];
};

type ComposerReceipt = Extract<
  SuggestionReceipt,
  { stage: "sent" | "withdrawn" }
>;

type Receipt = {
  id: string;
  status: ComposerReceipt;
};

export type SuggestComposerProps = {
  /** Identifies the selected object. Changing it starts a new composer. */
  contextId: string;
  agent: Pick<
    AgentMarkProps,
    "name" | "letter" | "tone" | "harness" | "provenance"
  > & { id: string };
  subject: { label: string; reference?: string };
  goal: { key: string; name: string; owner: string; forViewer: boolean };
  prefill: Readonly<Record<SuggestionKind, string>>;
  presentation?: "auto" | "popover" | "sheet";
  viewer?: boolean;
  defaultOpen?: boolean;
  initialDraft?: { text: string; kind: SuggestionKind | null };
  initialReceipt?: Receipt;
  initialAnchorIds?: readonly string[];
  renderAnchors?: (props: AnchorSlotProps) => ReactNode;
  /** Resolves with the stored receipt identifier and server-recorded send time. */
  onSend: (
    submission: SuggestionSubmission,
  ) => Promise<{ id: string; sent: ReceiptTime }>;
  /** Resolves with the server-recorded withdrawal time when withdrawal is allowed. */
  onWithdraw?: (receiptId: string) => Promise<ReceiptTime>;
  labels?: Partial<SuggestComposerLabels>;
  receiptLabels?: Partial<ReceiptLabels>;
};

type AnchorSlotProps = {
  anchorIds: readonly string[];
  onRemove: (id: string) => void;
  disabled: boolean;
  presentation: "popover" | "sheet";
  focusFallback: () => void;
};

// A component boundary tells the React Compiler the ref-reading fallback isn't called during render.
function AnchorSlot({
  render,
  ...props
}: AnchorSlotProps & { render: (props: AnchorSlotProps) => ReactNode }) {
  return render(props);
}

const phoneMedia = "(width < 640px)";

function subscribeToPhone(change: () => void) {
  const query = window.matchMedia(phoneMedia);
  query.addEventListener("change", change);
  return () => {
    query.removeEventListener("change", change);
  };
}

function isPhone() {
  return window.matchMedia(phoneMedia).matches;
}

function neverPhone() {
  return false;
}

export function SuggestComposer(props: SuggestComposerProps) {
  return (
    <Composer
      key={`${String(props.contextId.length)}:${props.contextId}${props.agent.id}`}
      {...props}
    />
  );
}

/** Place after the checks shown to viewers. */
export function SuggestComposerViewerNotice({
  heading,
  detail,
}: {
  heading?: string;
  detail?: string;
}) {
  const t = useTranslations();
  return (
    <p className={styles.viewer}>
      <Icon icon={Lock} />
      <span>
        <strong>
          {heading ?? t("ui.compositions.suggestComposer.viewerHeading")}
        </strong>{" "}
        {detail ?? t("ui.compositions.suggestComposer.viewerDetail")}
      </span>
    </p>
  );
}

function Composer({
  contextId,
  agent,
  subject,
  goal,
  prefill,
  presentation = "auto",
  viewer = false,
  defaultOpen = false,
  initialDraft,
  initialReceipt,
  initialAnchorIds = [],
  renderAnchors,
  onSend,
  onWithdraw,
  labels: labelOverrides,
  receiptLabels,
}: SuggestComposerProps) {
  const t = useTranslations();
  const labels: SuggestComposerLabels = {
    suggest: t("ui.compositions.suggestComposer.suggest"),
    suggestTo: t("ui.compositions.suggestComposer.suggestTo"),
    suggestAgain: t("ui.compositions.suggestComposer.suggestAgain"),
    close: t("ui.compositions.suggestComposer.close"),
    cancel: t("ui.compositions.suggestComposer.cancel"),
    done: t("ui.compositions.suggestComposer.done"),
    field: t("ui.compositions.suggestComposer.field"),
    placeholder: (agent) =>
      t("ui.compositions.suggestComposer.placeholder", { agent }),
    nextCall: (agent) =>
      t("ui.compositions.suggestComposer.nextCall", { agent }),
    sent: (time) => t("ui.compositions.suggestComposer.sent", { time }),
    sendFailed: t("ui.compositions.suggestComposer.sendFailed"),
    withdrawFailed: t("ui.compositions.suggestComposer.withdrawFailed"),
    goalChange: (agent, decider) =>
      decider
        ? t("ui.compositions.suggestComposer.goalChangeOther", {
            agent,
            decider,
          })
        : t("ui.compositions.suggestComposer.goalChangeSelf", { agent }),
    on: t("ui.compositions.suggestComposer.on"),
    kinds: t("ui.compositions.suggestComposer.kinds"),
    send: t("ui.compositions.suggestComposer.send"),
    sending: t("ui.compositions.suggestComposer.sending"),
    ...labelOverrides,
  };
  const phone = useSyncExternalStore(subscribeToPhone, isPhone, neverPhone);
  const sheet = presentation === "auto" ? phone : presentation === "sheet";
  const [open, setOpen] = useState(defaultOpen);
  const [anchor, setAnchor] = useState<HTMLDivElement | null>(null);
  const [text, setText] = useState(initialDraft?.text ?? "");
  const [kind, setKind] = useState<SuggestionKind | null>(
    initialDraft?.kind ?? null,
  );
  const [anchorIds, setAnchorIds] = useState(initialAnchorIds);
  const [receipt, setReceipt] = useState(initialReceipt);
  const [sending, setSending] = useState(false);
  const [error, setError] = useState("");
  const [message, setMessage] = useState("");
  const focusTarget = useRef<"done" | "trigger" | null>(null);
  const pending = useRef(false);
  const active = useRef(false);
  const textarea = useRef<HTMLTextAreaElement>(null);
  const done = useRef<HTMLButtonElement>(null);
  const trigger = useRef<HTMLButtonElement>(null);
  const [openedByMember, setOpenedByMember] = useState(false);
  const nextCall = labels.nextCall(agent.name);
  const ownerFirstName = personFirstName(goal.owner);

  useLayoutEffect(() => {
    active.current = true;
    return () => {
      active.current = false;
    };
  }, []);

  useLayoutEffect(() => {
    const target = focusTarget.current;
    focusTarget.current = null;
    if (target === "done" && open && !viewer)
      done.current?.focus({ preventScroll: true });
    if (target === "trigger" && !open && !viewer)
      trigger.current?.focus({ preventScroll: true });
  }, [receipt, open, viewer]);

  function removeAnchor(id: string) {
    if (!sending) {
      setAnchorIds((ids) => ids.filter((candidate) => candidate !== id));
    }
  }

  function chooseKind(next: SuggestionKind) {
    if (pending.current) return;
    setKind(next);
    if (!text.trim() || (kind && text === prefill[kind])) {
      setText(prefill[next]);
    }
    const field = textarea.current;
    field?.focus({ preventScroll: true });
    if (field) field.setSelectionRange(field.value.length, field.value.length);
  }

  function changeOpen(next: boolean) {
    if (next) {
      setOpenedByMember(true);
      if (
        (defaultOpen || openedByMember) &&
        !receipt &&
        !pending.current &&
        !error
      ) {
        clearDraft();
      }
    }
    setMessage("");
    setOpen(next);
  }

  async function send() {
    if (!text.trim() || pending.current || !open || viewer || receipt) return;
    pending.current = true;
    setError("");
    setMessage("");
    setSending(true);
    try {
      const result = await onSend({
        contextId,
        agentId: agent.id,
        text,
        kind,
        anchorIds,
      });
      if (!active.current) return;
      focusTarget.current = "done";
      setReceipt({
        id: result.id,
        status: { stage: "sent", sent: result.sent },
      });
      setMessage(`${labels.sent(result.sent.label)} ${nextCall}`);
    } catch {
      if (active.current) setError(labels.sendFailed);
    } finally {
      pending.current = false;
      if (active.current) setSending(false);
    }
  }

  async function withdraw(button: HTMLButtonElement, fromPanel: boolean) {
    if (
      !receipt ||
      receipt.status.stage !== "sent" ||
      !onWithdraw ||
      pending.current
    )
      return;
    pending.current = true;
    setError("");
    setMessage("");
    try {
      const time = await onWithdraw(receipt.id);
      if (!active.current) return;
      if (fromPanel && button === document.activeElement) {
        done.current?.focus({ preventScroll: true });
      }
      setReceipt({
        ...receipt,
        status: { ...receipt.status, stage: "withdrawn", time },
      });
    } catch {
      if (active.current) setError(labels.withdrawFailed);
    } finally {
      pending.current = false;
    }
  }

  function clearDraft() {
    setText("");
    setKind(null);
    setAnchorIds(initialAnchorIds);
  }

  function reset() {
    focusTarget.current = "trigger";
    setReceipt(undefined);
    clearDraft();
    setError("");
    setMessage("");
  }

  const heading = (
    <span className={styles.heading}>
      {labelOverrides?.suggestTo ? (
        <>
          <span>{labelOverrides.suggestTo}</span>
          <AgentMark
            name={agent.name}
            letter={agent.letter}
            tone={agent.tone}
            harness={agent.harness}
            provenance={agent.provenance}
            nested
          />
        </>
      ) : (
        t.rich("ui.compositions.suggestComposer.suggestToLine", {
          label: (chunks) => <span>{chunks}</span>,
          agent: () => (
            <AgentMark
              name={agent.name}
              letter={agent.letter}
              tone={agent.tone}
              harness={agent.harness}
              provenance={agent.provenance}
              nested
            />
          ),
        })
      )}
    </span>
  );

  const close = (
    <IconButton
      className={styles.close}
      icon={X}
      label={labels.close}
      size={sheet ? "md" : "sm"}
    />
  );
  const suggest = (
    <Button
      className={styles.trigger}
      leadingIcon={MessageSquare}
      ref={trigger}
      size={sheet ? "md" : "sm"}
    >
      {labels.suggest}
    </Button>
  );

  const rows = (control?: ReactNode) => (
    <>
      <div
        className={styles.row}
        data-presentation={sheet ? "sheet" : "popover"}
        ref={setAnchor}
      >
        <span className={styles.subject} dir="auto">
          {subject.label}
        </span>
        {subject.reference && (
          <span className={styles.reference}>{subject.reference}</span>
        )}
        {control}
      </div>
      {receipt && (!open || viewer) && (
        <ReceiptStatus
          labels={receiptLabels}
          className={styles.rowReceipt}
          recipient={agent}
          receipt={receipt.status}
          onWithdraw={
            onWithdraw && !viewer && receipt.status.stage === "sent"
              ? (event) => void withdraw(event.currentTarget, false)
              : undefined
          }
          withdrawnAction={
            viewer ? undefined : (
              <Link
                render={
                  <button
                    className={styles.again}
                    type="button"
                    onClick={reset}
                  />
                }
              >
                {labels.suggestAgain}
              </Link>
            )
          }
        />
      )}
      {error && (!open || viewer) && (
        <p className={styles.rowError} role="alert">
          {error}
        </p>
      )}
      <VisuallyHidden role="status">
        {!open || viewer ? message : ""}
      </VisuallyHidden>
    </>
  );

  const doneButton = (
    <Button size={sheet ? "md" : "sm"} ref={done}>
      {labels.done}
    </Button>
  );
  const doneControl = sheet ? (
    <DrawerClose
      className={styles.done}
      data-suggestion-done=""
      render={doneButton}
    >
      {labels.done}
    </DrawerClose>
  ) : (
    <PopoverClose
      className={styles.done}
      data-suggestion-done=""
      render={doneButton}
    />
  );
  const closeControl = sheet ? (
    <DrawerClose render={close}>
      <Icon icon={X} />
    </DrawerClose>
  ) : (
    <PopoverClose render={close} />
  );
  const body = receipt ? (
    <div className={styles.sent}>
      <p className={styles.quote} dir="auto">
        “<bdi>{text}</bdi>”
      </p>
      <p className={styles.on}>
        {labels.on} {subject.label}
      </p>
      <ReceiptStatus
        labels={receiptLabels}
        recipient={agent}
        receipt={receipt.status}
        onWithdraw={
          onWithdraw && receipt.status.stage === "sent"
            ? (event) => void withdraw(event.currentTarget, true)
            : undefined
        }
      />
      {error && (
        <p className={styles.error} role="alert">
          {error}
        </p>
      )}
      {doneControl}
    </div>
  ) : (
    <div className={styles.draft}>
      {!sheet && closeControl}
      {renderAnchors && (
        <div className={styles.anchorSlot}>
          <AnchorSlot
            render={renderAnchors}
            anchorIds={anchorIds}
            onRemove={removeAnchor}
            disabled={sending}
            presentation={sheet ? "sheet" : "popover"}
            focusFallback={() =>
              textarea.current?.focus({ preventScroll: true })
            }
          />
        </div>
      )}
      <div className={styles.kinds} role="group" aria-label={labels.kinds}>
        {kinds.map(([value, label]) => (
          <Button
            key={value}
            size={sheet ? "md" : "sm"}
            aria-pressed={kind === value}
            disabled={sending}
            onClick={() => {
              chooseKind(value);
            }}
          >
            {t(label)}
          </Button>
        ))}
      </div>
      <Textarea
        ref={textarea}
        dir="auto"
        className={styles.textarea}
        data-initial-suggestion=""
        value={text}
        onValueChange={setText}
        aria-label={labels.field}
        placeholder={labels.placeholder(agent.name)}
        readOnly={sending}
        submitShortcut="mod+enter"
        onSubmit={() => {
          void send();
        }}
      />
      {kind === "change" && (
        <p className={styles.goal}>
          <strong>
            {labels.goalChange(
              agent.name,
              goal.forViewer ? null : ownerFirstName,
            )}
          </strong>
          <span>
            {goal.key} {goal.name}
          </span>
        </p>
      )}
      {error && (
        <p className={styles.error} role="alert">
          {error}
        </p>
      )}
      <div className={styles.footer}>
        <Button
          variant="primary"
          size={sheet ? "lg" : "md"}
          aria-busy={sending}
          disabled={sending || !text.trim()}
          focusableWhenDisabled
          leadingIcon={sending ? undefined : Send}
          onClick={() => void send()}
        >
          {sending ? (
            <>
              <Spinner className={styles.spinner} /> {labels.sending}
            </>
          ) : (
            labels.send
          )}
        </Button>
        {sheet && (
          <DrawerClose
            render={<Button size="lg" variant="secondary" disabled={sending} />}
          >
            {labels.cancel}
          </DrawerClose>
        )}
        <p className={styles.hint}>{nextCall}</p>
      </div>
    </div>
  );

  if (viewer) return rows();

  return sheet ? (
    <PhoneSheet open={open} onOpenChange={changeOpen}>
      {rows(<PhoneSheetTrigger render={suggest} />)}
      <PhoneSheetContent
        className={styles.sheet}
        variant="question"
        title={
          receipt ? (
            <VisuallyHidden>
              {labelOverrides?.suggestTo ? (
                <>
                  {labelOverrides.suggestTo} <bdi>{agent.name}</bdi>
                </>
              ) : (
                t.rich("ui.compositions.suggestComposer.suggestToName", {
                  name: agent.name,
                  v: (value) => <bdi>{value}</bdi>,
                })
              )}
            </VisuallyHidden>
          ) : (
            heading
          )
        }
        initialFocus={
          openedByMember && !receipt ? "[data-initial-suggestion]" : "content"
        }
      >
        {body}
        <VisuallyHidden role="status">{open ? message : ""}</VisuallyHidden>
      </PhoneSheetContent>
    </PhoneSheet>
  ) : (
    <Popover presentation="popover" open={open} onOpenChange={changeOpen}>
      {rows(<PopoverTrigger render={suggest} />)}
      <PopoverContent
        className={styles.popover}
        anchor={anchor}
        align="end"
        sideOffset={6}
        initialFocus={
          openedByMember
            ? receipt
              ? "[data-suggestion-done]"
              : "[data-initial-suggestion]"
            : "none"
        }
      >
        {receipt ? (
          <PopoverTitle render={<VisuallyHidden />}>
            {labelOverrides?.suggestTo ? (
              <>
                {labelOverrides.suggestTo} <bdi>{agent.name}</bdi>
              </>
            ) : (
              t.rich("ui.compositions.suggestComposer.suggestToName", {
                name: agent.name,
                v: (value) => <bdi>{value}</bdi>,
              })
            )}
          </PopoverTitle>
        ) : (
          <PopoverTitle className={styles.title}>{heading}</PopoverTitle>
        )}
        {body}
        <VisuallyHidden role="status">{open ? message : ""}</VisuallyHidden>
      </PopoverContent>
    </Popover>
  );
}
