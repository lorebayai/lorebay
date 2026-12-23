"use client";

import { Check, Download, KeyRound, Lock } from "lucide-react";
import {
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type RefObject,
} from "react";
import { Icon } from "../../../icon";
import { PhoneSheet, PhoneSheetContent } from "../../../patterns/phone-sheet";
import { Button, type ButtonProps } from "../../../primitives/button";
import { CopyButton } from "../../../primitives/copy-button";
import { ClipboardCompletion } from "../../../primitives/copy-button/clipboard-completion";
import {
  Dialog,
  DialogBackdrop,
  DialogBody,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "../../../primitives/dialog";
import { VisuallyHidden } from "../../../primitives/visually-hidden";
import { useOverflowProps } from "../../../styles/overflow";
import styles from "./secret-once-field.module.css";

export interface OnceToken {
  /** Unique to one creation, even if the name or value is reused. */
  id: string;
  name: string;
  organization: string;
  scope: string;
  expires: string;
  value: string;
}

export interface OnceBackupCodes {
  /** Unique to one issuance. */
  id: string;
  values: readonly string[];
}

export type SecretOnceDismissal = "copied" | "skipped" | "saved";

type SharedProps = {
  returnFocus?: RefObject<HTMLElement | null>;
  /** The caller releases its secret when it receives this acknowledgement. */
  onDismiss: (id: string, result: SecretOnceDismissal) => void;
};

export type SecretOnceFieldProps = SharedProps &
  (
    | {
        variant: "token";
        secret: OnceToken | null;
        presentation?: "dialog" | "sheet";
        stage?: never;
      }
    | {
        variant: "backup-codes";
        secret: OnceBackupCodes | null;
        presentation?: "dialog" | "sheet";
        stage?: "authenticator-setup";
      }
  );

const downloadName = "lorebay-backup-codes.txt";
const backupDescription =
  "Each code signs you in once if you lose your phone. They show only now; New codes replaces them.";
const setupDescription =
  "Step 2 of 2 · Each code signs you in once if you lose this phone. You’ll only see these codes now.";

export function maskOnceToken(value: string) {
  return value.length > 7 ? `${value.slice(0, 4)}…${value.slice(-3)}` : "•••";
}

export function MaskedToken({ masked }: { masked: string }) {
  return <code className={styles.mono}>{masked}</code>;
}

function startDownload(text: string) {
  const file = new Blob([text], { type: "text/plain;charset=utf-8" });
  const url = URL.createObjectURL(file);
  const link = document.createElement("a");
  try {
    link.href = url;
    link.download = downloadName;
    link.hidden = true;
    document.body.append(link);
    link.click();
  } finally {
    link.remove();
    // The browser may still need the URL after the click has returned.
    setTimeout(() => {
      URL.revokeObjectURL(url);
    }, 1000);
  }
}

type Interaction = {
  id: string | undefined;
  closed: boolean;
  copied: boolean;
  ask: boolean;
  backupSaved: boolean;
};

type TokenCopyIntent = "copy" | "copy-and-close";
type TokenCopy = {
  intent: TokenCopyIntent;
  onDismiss: SharedProps["onDismiss"];
};

export function SecretOnceField(props: SecretOnceFieldProps) {
  const { secret, returnFocus, onDismiss } = props;
  const setup = props.stage === "authenticator-setup";
  const id = secret?.id;
  const [interaction, setInteraction] = useState<Interaction>({
    id,
    closed: false,
    copied: false,
    ask: false,
    backupSaved: false,
  });
  if (interaction.id !== id) {
    setInteraction({
      id,
      closed: false,
      copied: false,
      ask: false,
      backupSaved: false,
    });
  }

  const open = Boolean(secret && !interaction.closed);
  const current = useRef<string | undefined>(undefined);
  const pendingCopies = useRef(new Map<string, TokenCopy>());
  const manualCopy = useRef<TokenCopy | null>(null);
  const copyAndClose = useRef<HTMLButtonElement>(null);
  const firstCopy = useRef<HTMLButtonElement>(null);
  const lastOpenId = useRef<string | undefined>(undefined);
  const selection = useRef<HTMLElement>(null);
  const descriptionId = useId();

  useLayoutEffect(() => {
    current.current = open ? id : undefined;
    if (
      !setup &&
      open &&
      lastOpenId.current !== undefined &&
      lastOpenId.current !== id
    ) {
      firstCopy.current?.focus({ preventScroll: true });
    }
    lastOpenId.current = current.current;
    return () => {
      current.current = undefined;
      manualCopy.current = null;
    };
  }, [id, open, setup]);
  useLayoutEffect(() => {
    if (interaction.ask) copyAndClose.current?.focus({ preventScroll: true });
  }, [interaction.ask]);

  function closeReceipt(receiptId: string) {
    if (current.current !== receiptId) return;
    current.current = undefined;
    manualCopy.current = null;
    setInteraction((previous) =>
      previous.id === receiptId
        ? { ...previous, closed: true, ask: false }
        : previous,
    );
  }

  function dismiss(result: SecretOnceDismissal) {
    if (id === undefined || current.current !== id) return;
    pendingCopies.current.delete(id);
    closeReceipt(id);
    onDismiss(id, result);
  }

  function requestTokenClose(fromEscape = false) {
    if (interaction.copied) {
      dismiss("copied");
    } else if (fromEscape && interaction.ask) {
      copyAndClose.current?.click();
    } else {
      setInteraction((previous) => ({ ...previous, ask: true }));
    }
  }

  function startTokenCopy(intent: TokenCopyIntent) {
    if (id === undefined || current.current !== id) return false;
    const pending = pendingCopies.current.get(id);
    if (!pending || (intent === "copy-and-close" && pending.intent === "copy"))
      pendingCopies.current.set(id, { intent, onDismiss });
    return !pending;
  }

  function acknowledgeCopy(receiptId: string, copy: TokenCopy) {
    closeReceipt(receiptId);
    try {
      copy.onDismiss(receiptId, "copied");
    } catch {
      // The copy already settled and released the receipt's acknowledgement.
    }
  }

  function finishClipboardCopy(result: "copied" | "failed") {
    if (id === undefined) return;
    const copy = pendingCopies.current.get(id);
    if (!copy) return;
    pendingCopies.current.delete(id);
    if (current.current === id)
      manualCopy.current = result === "failed" ? copy : null;
    if (result === "copied" && copy.intent === "copy-and-close")
      acknowledgeCopy(id, copy);
  }

  function finishTokenCopy(result: "copied" | "failed") {
    if (result !== "copied" || id === undefined || current.current !== id)
      return;
    const copy = manualCopy.current;
    manualCopy.current = null;
    if (copy?.intent === "copy-and-close") {
      pendingCopies.current.delete(id);
      acknowledgeCopy(id, copy);
    } else {
      setInteraction((previous) => ({ ...previous, copied: true, ask: false }));
    }
  }

  const focus = returnFocus ? () => returnFocus.current : undefined;

  if (props.variant === "token") {
    const token = props.secret;
    const tokenSheet = props.presentation === "sheet";
    const description = token && (
      <>
        <span>{token.name}</span> · acts in {token.organization} · {token.scope}{" "}
        · expires {token.expires}
      </>
    );
    const status = (
      <p className={styles.line} role="status">
        {interaction.copied ? (
          <>
            <Icon icon={Check} className={styles.check} />
            <span>Copied. It won't be shown again.</span>
          </>
        ) : (
          <>
            <Icon icon={KeyRound} />
            <span>Copy this token now. It won't be shown again.</span>
          </>
        )}
      </p>
    );
    const value = (
      <div className={styles.tokenField}>
        <code ref={selection} className={styles.token} dir="ltr">
          {token && (open ? token.value : maskOnceToken(token.value))}
        </code>
      </div>
    );
    const actions = open && token && (
      <>
        {interaction.ask && (
          <p className={styles.question}>
            You haven't copied it. Close anyway?
          </p>
        )}
        <ClipboardCompletion value={finishClipboardCopy}>
          <CopyButton
            key={token.id}
            ref={interaction.ask ? copyAndClose : firstCopy}
            variant="primary"
            size="page-action"
            text={token.value}
            label={interaction.ask ? "Copy and close" : "Copy"}
            selectionRef={selection}
            persistFailure
            onClick={(event) => {
              if (
                !startTokenCopy(interaction.ask ? "copy-and-close" : "copy")
              ) {
                event.preventDefault();
              }
            }}
            onResult={finishTokenCopy}
          />
        </ClipboardCompletion>
        <Button
          size="page-action"
          variant="ghost"
          onClick={() => {
            if (interaction.ask) dismiss("skipped");
            else requestTokenClose();
          }}
        >
          {interaction.ask ? "Close anyway" : "Done"}
        </Button>
      </>
    );
    if (tokenSheet) {
      return (
        <PhoneSheet
          open={open}
          dismissible={false}
          onDismissAttempt={(details) => {
            if (details.reason === "escape-key") requestTokenClose(true);
          }}
        >
          <PhoneSheetContent
            title="Token created"
            context={
              description ? (
                <span id={descriptionId}>{description}</span>
              ) : undefined
            }
            aria-describedby={descriptionId}
            finalFocus={focus}
          >
            <div className={styles.tokenSheetBody}>
              {status}
              {value}
            </div>
            <div className={styles.footer} data-sheet="">
              {actions}
            </div>
          </PhoneSheetContent>
        </PhoneSheet>
      );
    }
    return (
      <Dialog
        presentation="dialog"
        open={open}
        closeOnOutsidePress={false}
        onOpenChange={(next, details) => {
          if (next || details.reason !== "escape-key") return;
          details.cancel();
          requestTokenClose(true);
        }}
      >
        <DialogBackdrop className={styles.backdrop} />
        <DialogContent
          className={styles.dialog}
          data-token-receipt=""
          finalFocus={focus}
          aria-describedby={descriptionId}
        >
          <header className={styles.header}>
            <DialogTitle className={styles.title}>Token created</DialogTitle>
          </header>
          <DialogBody className={styles.tokenBody}>
            {description && (
              <p className={styles.description} id={descriptionId}>
                {description}
              </p>
            )}
            {status}
            {value}
          </DialogBody>
          <div className={styles.footer}>{actions}</div>
        </DialogContent>
      </Dialog>
    );
  }

  const sheet = props.presentation === "sheet";
  const contents = (
    <BackupCodes
      key={id}
      codes={open ? props.secret : null}
      copyRef={firstCopy}
      sheet={sheet}
      setup={setup}
      saved={interaction.backupSaved}
      onSave={() => {
        if (!setup && id !== undefined && current.current === id) {
          setInteraction((previous) =>
            previous.backupSaved || previous.id !== id
              ? previous
              : { ...previous, backupSaved: true },
          );
        }
      }}
      onAcknowledge={() => {
        dismiss("saved");
      }}
    />
  );

  if (setup) {
    const presentation = sheet ? "sheet" : "dialog";
    return (
      <Dialog
        key={presentation}
        presentation={presentation}
        open={open}
        dismissible={false}
      >
        <DialogBackdrop />
        <DialogContent layout="form" initialFocus="content" finalFocus={focus}>
          <DialogHeader>
            <DialogTitle>Save your backup codes</DialogTitle>
          </DialogHeader>
          {contents}
        </DialogContent>
      </Dialog>
    );
  }

  if (sheet) {
    return (
      <PhoneSheet open={open} dismissible={false}>
        <PhoneSheetContent
          title="Save your backup codes"
          context={backupDescription}
          finalFocus={focus}
        >
          {contents}
        </PhoneSheetContent>
      </PhoneSheet>
    );
  }

  return (
    <Dialog presentation="dialog" open={open} dismissible={false}>
      <DialogBackdrop className={styles.backdrop} />
      <DialogContent
        className={styles.dialog}
        finalFocus={focus}
        aria-describedby={descriptionId}
      >
        <header className={styles.header}>
          <DialogTitle className={styles.title}>
            Save your backup codes
          </DialogTitle>
          <p className={styles.description} id={descriptionId}>
            {backupDescription}
          </p>
        </header>
        {contents}
      </DialogContent>
    </Dialog>
  );
}

/** Backup codes on a page of their own, whose main action follows them. */
export function BackupCodesPanel({
  codes,
  copyable = true,
}: {
  codes: readonly string[];
  /** False where the page has no script to copy or download with. */
  copyable?: boolean;
}) {
  return (
    <div className={styles.setupCodes} data-variant="page">
      <CodeList
        values={codes}
        size="page-action"
        copyable={copyable}
        confirmDownload
      />
    </div>
  );
}

function CodeList({
  values,
  size,
  copyRef,
  copyable,
  confirmDownload,
  onSave,
}: {
  values: readonly string[] | undefined;
  size: ButtonProps["size"];
  copyRef?: RefObject<HTMLButtonElement | null>;
  copyable: boolean;
  confirmDownload: boolean;
  onSave?: () => void;
}) {
  const [download, setDownload] = useState<"idle" | "success" | "failed">(
    "idle",
  );
  const reset = useRef<ReturnType<typeof setTimeout>>(undefined);
  const overflow = useOverflowProps("inline");
  const { ref: measureCodes, ...overflowAttrs } = overflow;
  const codeList = useRef<HTMLOListElement>(null);
  const copied = useRef(false);
  useLayoutEffect(
    () => () => {
      clearTimeout(reset.current);
    },
    [],
  );

  const count = values?.length ?? 10;
  const text = values?.join("\n") ?? "";

  function finishCopy(result: "copied" | "failed") {
    if (result !== "copied" || copied.current) return;
    copied.current = true;
    onSave?.();
  }

  function downloadCodes() {
    if (!values) return;
    clearTimeout(reset.current);
    try {
      startDownload(`${text}\n`);
      onSave?.();
      setDownload("success");
      reset.current = setTimeout(() => {
        setDownload("idle");
      }, 1600);
    } catch {
      setDownload("failed");
    }
  }

  return (
    <>
      <ol
        className={styles.codes}
        aria-label={`${String(count)} backup codes`}
        role="list"
        {...overflowAttrs}
        ref={(element) => {
          measureCodes(element);
          codeList.current = element;
        }}
      >
        {values?.map((code) => (
          <li key={code}>{code}</li>
        ))}
      </ol>
      {copyable && (
        <div className={styles.actions}>
          {values && (
            <ClipboardCompletion value={finishCopy}>
              <CopyButton
                ref={copyRef}
                text={text}
                size={size}
                selectionRef={codeList}
                onResult={finishCopy}
              />
            </ClipboardCompletion>
          )}
          <Button
            size={size}
            leadingIcon={Download}
            successful={confirmDownload && download === "success"}
            successLabel={confirmDownload ? "Downloaded" : undefined}
            onClick={downloadCodes}
          >
            Download
          </Button>
        </div>
      )}
      <VisuallyHidden role="status">
        {download === "success" && `Downloaded ${downloadName}`}
        {download === "failed" &&
          "Couldn't download the backup codes. Try again."}
      </VisuallyHidden>
      {download === "failed" && (
        <p className={styles.description}>
          Couldn't download the backup codes. Try again.
        </p>
      )}
    </>
  );
}

function BackupCodes({
  codes,
  copyRef,
  sheet,
  setup,
  saved,
  onSave,
  onAcknowledge,
}: {
  codes: OnceBackupCodes | null;
  copyRef: RefObject<HTMLButtonElement | null>;
  sheet: boolean;
  setup: boolean;
  saved: boolean;
  onSave: () => void;
  onAcknowledge: () => void;
}) {
  const lockId = useId();
  const contents = (
    <CodeList
      values={codes?.values}
      size={setup ? (sheet ? "page-action" : "md") : sheet ? "touch" : "sm"}
      copyRef={copyRef}
      copyable
      confirmDownload={!setup}
      onSave={onSave}
    />
  );

  const acknowledgement = (
    <>
      {!setup && !saved && (
        <p className={styles.reason} id={lockId}>
          <Icon icon={Lock} />
          <span>Copy or download them first</span>
        </p>
      )}
      <Button
        variant="primary"
        size={setup ? "page-action" : sheet ? "touch" : "md"}
        disabled={!codes || (!setup && !saved)}
        focusableWhenDisabled={!setup}
        aria-describedby={setup || saved ? undefined : lockId}
        onClick={onAcknowledge}
      >
        I saved them
      </Button>
    </>
  );

  if (setup) {
    return (
      <>
        <DialogBody>
          <DialogDescription>{setupDescription}</DialogDescription>
          <div
            className={styles.setupCodes}
            data-variant={sheet ? "sheet" : "dialog"}
          >
            {contents}
          </div>
        </DialogBody>
        <DialogFooter>{acknowledgement}</DialogFooter>
      </>
    );
  }

  return (
    <div
      className={styles.codesContent}
      data-variant={sheet ? "sheet" : "dialog"}
    >
      {contents}
      <div className={styles.footer}>{acknowledgement}</div>
    </div>
  );
}
