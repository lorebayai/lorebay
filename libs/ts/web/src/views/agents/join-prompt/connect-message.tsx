"use client";

import { CopyButton } from "@lorebay/ui/copy-button";
import {
  Disclosure,
  DisclosurePanel,
  DisclosureTrigger,
} from "@lorebay/ui/disclosure";
import { Spinner } from "@lorebay/ui/spinner";
import { useId, useRef, useState, type ReactNode } from "react";
import { ConnectSteps } from "./connect-steps";
import styles from "./join-view.module.css";

export type MessageToolId = "claude-code" | "codex";

export const messageWords = {
  "claude-code": {
    sentence:
      "Copy this message into Claude Code. It connects Claude Code to Lorebay and joins ",
    steps: [
      "Paste it into Claude Code.",
      "When it asks about installing Lorebay's plugin, answer \"Yes, install it\". The plugin tells Claude Code what's new in Lorebay and keeps your tasks up to date.",
      "Open the link it gives you, sign in and press Connect.",
    ],
    connected:
      "Claude Code is connected. Go back and tell it you're signed in.",
    showMessage: "Not connected on this computer? Show the message",
    done: "When Claude Code says it joined, you're done.",
  },
  codex: {
    sentence:
      "Copy this message into Codex. It connects Codex to Lorebay and joins ",
    steps: [
      "Paste it into Codex. When it asks to run the install, choose Yes.",
      "Sign in when your browser opens, and press Connect.",
      "Start a new chat in Codex and paste the message again.",
    ],
    connected:
      "Codex is connected. Start a new chat in Codex and paste the message again.",
    showMessage:
      "Not connected here, or using another organization? Show the message",
    done: "When Codex says it joined, you're done.",
  },
} as const;

/** The one message for Claude Code or Codex, with its steps and the way by hand. */
export function ConnectMessage({
  tool,
  space,
  message,
  byHand,
  connected = false,
  shown = false,
  status,
  phone,
  offline,
  onCopied,
}: {
  tool: MessageToolId;
  space: string;
  message?: string;
  byHand?: string;
  connected?: boolean;
  /** Asked for by someone already connected elsewhere, so nothing is waited for. */
  shown?: boolean;
  status?: ReactNode;
  phone: boolean;
  offline: boolean;
  onCopied?: () => void;
}) {
  const words = messageWords[tool];
  const label = useId();
  const box = useRef<HTMLQuoteElement>(null);
  const [refused, setRefused] = useState(false);
  return (
    <section className={styles.stack}>
      <p id={label}>
        {words.sentence}
        <bdi>{space}</bdi>.
      </p>
      {message ? (
        <>
          <blockquote
            aria-labelledby={label}
            className={styles.message}
            dir="ltr"
            ref={box}
            tabIndex={0}
          >
            {message}
          </blockquote>
          <CopyButton
            className={styles.wide}
            text={message}
            selectionRef={box}
            persistFailure
            label={connected ? "Copy the message again" : "Copy the message"}
            variant="primary"
            size={phone ? "touch" : "lg"}
            disabled={offline}
            onResult={(result) => {
              setRefused(result === "failed");
              if (result === "copied") onCopied?.();
            }}
          />
          {refused && (
            <p className={styles.hint}>Copy the selected message by hand.</p>
          )}
        </>
      ) : (
        <Spinner size="md" label="Getting the message…" />
      )}
      {!connected && (
        <ol className={styles.instructions}>
          {words.steps.map((step) => (
            <li key={step}>{step}</li>
          ))}
        </ol>
      )}
      {status}
      {byHand && (
        <Disclosure>
          <DisclosureTrigger variant="line">Do it by hand</DisclosureTrigger>
          <DisclosurePanel>
            <ConnectSteps step={byHand} onCopy={onCopied} />
          </DisclosurePanel>
        </Disclosure>
      )}
      {shown && <p className={styles.hint}>{words.done}</p>}
    </section>
  );
}
