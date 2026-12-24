import type { OverlayLifecycle } from "../../../../shell/overlay-presence";
import { Button } from "@lorebay/ui/button";
import type { ConfirmationPresence } from "../../../../shell/confirm-dialog-presence";
import { ConfirmDialog } from "@lorebay/ui/confirm-dialog";
import { CopyButton } from "@lorebay/ui/copy-button";
import {
  Dialog,
  DialogBackdrop,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogTitle,
} from "@lorebay/ui/dialog";
import { Menu, MenuContent, MenuItem, MenuTrigger } from "@lorebay/ui/menu";
import { Notice } from "@lorebay/ui/notice";
import { Textarea } from "@lorebay/ui/textarea";
import { ChevronDown } from "lucide-react";
import {
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type RefObject,
} from "react";
import { Who } from "./frame";
import css from "./decision-dialogs.module.css";

export function AskForReview({
  phone,
  reviewers,
  onSelect,
  initialOpen = false,
}: {
  phone: boolean;
  reviewers: readonly string[];
  onSelect: (name: string) => void;
  initialOpen?: boolean;
}) {
  return (
    <Menu presentation={phone ? "sheet" : "popover"} defaultOpen={initialOpen}>
      <MenuTrigger
        render={
          <Button
            className={phone ? css.phoneReviewTrigger : undefined}
            size={phone ? "touch" : "lg"}
            trailingIcon={ChevronDown}
          />
        }
      >
        Ask for review
      </MenuTrigger>
      <MenuContent aria-label="Choose a reviewer">
        {reviewers.map((name) => (
          <MenuItem
            key={name}
            onSelect={() => {
              onSelect(name);
            }}
          >
            <Who name={name} size="sm" />
          </MenuItem>
        ))}
      </MenuContent>
    </Menu>
  );
}

// "Yes, cancel task" takes the place of "Cancel task", so a repeated tap would confirm the sentence unread.
const confirmDelay = 500;

export function CancelTaskDialog({
  presence,
  focusRoot,
  phone,
  agent,
  harness,
  sponsor,
  sponsorIsViewer,
  pending = false,
  preview,
  error,
  refused = false,
  onCancel,
  onConfirm,
}: {
  presence: ConfirmationPresence;
  focusRoot: RefObject<HTMLElement | null>;
  phone: boolean;
  agent: string;
  harness?: string;
  sponsor: string;
  sponsorIsViewer: boolean;
  pending?: boolean;
  /** The server's sentence to confirm, which makes this the confirm step. */
  preview?: string;
  error?: string;
  /** Set once the server says the task can't be canceled, so a repeat can't help. */
  refused?: boolean;
  onCancel: () => void;
  onConfirm: (reason: string) => void;
}) {
  const [reason, setReason] = useState("");
  const inputId = useId();
  const origin = useRef(
    typeof document === "undefined" ? null : document.activeElement,
  );
  const sentence = useRef<HTMLSpanElement>(null);
  const [confirmReady, setConfirmReady] = useState(false);
  useLayoutEffect(() => {
    if (!preview) return;
    sentence.current?.focus();
    const timer = setTimeout(() => {
      setConfirmReady(true);
    }, confirmDelay);
    return () => {
      clearTimeout(timer);
      setConfirmReady(false);
    };
  }, [preview]);
  const trimmedReason = reason.trim();
  const confirmLabel = preview ? "Yes, cancel task" : "Cancel task";
  const cancelLead = preview
    ?.trim()
    .match(
      /^(Cancel [A-Za-z]+-\d+\?) This closes its record but cannot stop its agent\. The person it acts for is told why\.$/iu,
    )?.[1];
  const consequence = (
    <>
      Closes the task. {agent} can keep working.{" "}
      {sponsorIsViewer ? (
        "You are told\u00a0why."
      ) : (
        <>
          <span className={css.personName}>{sponsor}</span>
          {" is told\u00a0why."}
        </>
      )}
    </>
  );
  return (
    <ConfirmDialog
      className={css.cancel}
      presentation={phone ? "sheet" : "dialog"}
      {...presence}
      dismissible={!pending}
      onOpenChange={(open, details) => {
        if (open || pending) return;
        if (details.returnValue !== "confirm") {
          onCancel();
          return;
        }
        details.cancel();
        onConfirm(trimmedReason);
      }}
      finalFocus={() => {
        const root = focusRoot.current;
        const opener = root?.querySelector<HTMLElement>("[data-cancel-task]");
        const status = root?.querySelector<HTMLElement>("[data-task-status]");
        if (status && !opener) return status;
        return origin.current instanceof HTMLElement &&
          origin.current.isConnected &&
          origin.current !== document.body
          ? origin.current
          : (opener ?? root?.querySelector<HTMLElement>("[data-task-menu]"));
      }}
      variant="required-reason"
      tone="danger"
      title="Cancel task"
      description={
        <span className={css.cancelDescription}>
          <span className={css.people}>
            <Who name={agent} size="sm" harness={harness} /> for{" "}
            <Who name={sponsor} size="sm" />
          </span>
          {preview ? (
            <span ref={sentence} className={css.preview} tabIndex={-1}>
              {cancelLead ? (
                <>
                  {cancelLead} {consequence}
                </>
              ) : (
                preview
              )}
            </span>
          ) : (
            <span>{consequence}</span>
          )}
        </span>
      }
      reason={
        <div className={css.field}>
          <label htmlFor={inputId}>Reason (required)</label>
          <Textarea
            id={inputId}
            rows={3}
            maxLength={2000}
            required
            readOnly={pending}
            value={reason}
            onChange={(event) => {
              setReason(event.currentTarget.value);
            }}
          />
        </div>
      }
      reasonFilled={Boolean(trimmedReason)}
      blockedLabel="Add a reason to cancel"
      cancelLabel="Keep the task"
      confirmLabel={confirmLabel}
      confirmDisabled={
        pending || refused || (Boolean(preview) && !confirmReady)
      }
      confirmLoading={refused ? false : pending || undefined}
      confirmLoadingLabel={confirmLabel}
    >
      {error && !pending && (
        <Notice role="alert" tone="danger" variant="tinted">
          {error}
        </Notice>
      )}
    </ConfirmDialog>
  );
}

export function StopPromptDialog({
  lifecycle,
  phone,
  agent,
  text,
  onClose,
  finalFocus,
}: {
  lifecycle: OverlayLifecycle;
  phone: boolean;
  agent: string;
  text: string;
  onClose: () => void;
  finalFocus: () => HTMLElement | null;
}) {
  const prompt = useRef<HTMLParagraphElement>(null);
  return (
    <Dialog
      presentation={phone ? "sheet" : "dialog"}
      {...lifecycle}
      onOpenChange={(open) => {
        if (!open) onClose();
      }}
    >
      <DialogBackdrop />
      <DialogContent
        inert={!lifecycle.open}
        finalFocus={finalFocus}
        className={css.dialog}
        data-phone={phone || undefined}
        initialFocus="content"
      >
        <div className={css.form}>
          <div className={css.body}>
            <DialogTitle className={css.title}>
              Stop prompt for {agent}
            </DialogTitle>
            <DialogDescription className={css.description}>
              Stopping happens in {agent}’s own chat.
            </DialogDescription>
            <p className={css.promptText} ref={prompt}>
              {text}
            </p>
          </div>
          <div className={css.actions}>
            <CopyButton
              text={text}
              label="Copy stop prompt"
              selectionRef={prompt}
              copiedLabel="Copied"
              size={phone ? "touch" : "lg"}
            />
          </div>
        </div>
        <DialogClose className={css.close} />
      </DialogContent>
    </Dialog>
  );
}

export function AskSponsorDialog({
  lifecycle,
  phone,
  sponsor,
  subject,
  onClose,
  onSend,
  finalFocus,
}: {
  lifecycle?: OverlayLifecycle;
  phone: boolean;
  sponsor: string;
  subject: string;
  onClose: () => void;
  onSend: (words: string) => void;
  finalFocus?: () => HTMLElement | null;
}) {
  const [words, setWords] = useState("");
  const input = useId();
  return (
    <Dialog
      presentation={phone ? "sheet" : "dialog"}
      open={lifecycle?.open ?? true}
      onOpenChangeComplete={lifecycle?.onOpenChangeComplete}
      onOpenChange={(open) => {
        if (!open) onClose();
      }}
    >
      <DialogBackdrop />
      <DialogContent
        inert={lifecycle?.open === false}
        finalFocus={finalFocus}
        className={css.dialog}
        data-phone={phone || undefined}
        initialFocus="content"
      >
        <form
          className={css.form}
          onSubmit={(event) => {
            event.preventDefault();
            if (words.trim()) onSend(words.trim());
          }}
        >
          <div className={css.body}>
            <DialogTitle className={css.title}>{subject}</DialogTitle>
            <DialogDescription className={css.description}>
              Your question will wait on {sponsor}.
            </DialogDescription>
            <div className={css.field}>
              <label htmlFor={input}>Your question</label>
              <Textarea
                id={input}
                rows={3}
                required
                value={words}
                onChange={(event) => {
                  setWords(event.currentTarget.value);
                }}
              />
            </div>
          </div>
          <div className={css.actions}>
            <Button
              type="submit"
              size={phone ? "touch" : "lg"}
              disabled={!words.trim()}
            >
              Send question
            </Button>
          </div>
        </form>
        <DialogClose className={css.close} />
      </DialogContent>
    </Dialog>
  );
}
