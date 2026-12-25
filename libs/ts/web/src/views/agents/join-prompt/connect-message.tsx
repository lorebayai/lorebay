"use client";

import { CopyButton } from "@lorebay/ui/copy-button";
import {
  Disclosure,
  DisclosurePanel,
  DisclosureTrigger,
} from "@lorebay/ui/disclosure";
import { Spinner } from "@lorebay/ui/spinner";
import {
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { ConnectSteps } from "./connect-steps";
import styles from "./join-view.module.css";

export type MessageToolId = "claude-code" | "codex" | "antigravity";

export const messageWords = {
  "claude-code": {
    sentence:
      "Copy this message into Claude Code. It connects Claude Code to Lorebay",
    steps: [
      "Paste it into Claude Code.",
      "When it asks, type /reload-plugins and then “go on”.",
      "Open the link it gives you, sign in and press Connect.",
    ],
    connected:
      "Claude Code is connected. Go back to it and say what you want to work on.",
    showMessage: "Not connected on this computer? Show the message",
    done: "When Claude Code says it joined, you're done.",
  },
  codex: {
    sentence: "Copy this message into Codex. It connects Codex to Lorebay",
    steps: [
      "Paste it into Codex.",
      "Sign in when your browser opens, and press Connect.",
      "Start a new chat in Codex and paste the message again.",
    ],
    connected:
      "Codex is connected. Start a new chat in Codex and paste the message again.",
    showMessage:
      "Not connected here, or using another organization? Show the message",
    done: "When Codex says it joined, you're done.",
  },
  antigravity: {
    sentence:
      "Copy this message into agy, Antigravity's CLI. It connects agy to Lorebay",
    steps: [
      "Paste it into a new conversation in agy.",
      "When it asks, type /mcp, choose lorebay, then Authenticate. Sign in, press Connect and paste the code back into agy.",
      "Press Esc and tell it you're signed in.",
    ],
    connected:
      "Antigravity is connected. Go back to agy, press Esc and tell it you're signed in.",
    showMessage:
      "Not connected here, or using another organization? Show the message",
    done: "When Antigravity says it joined, you're done.",
  },
} as const;

/** The one message for Claude Code, Codex or Antigravity, with its steps and the way by hand. */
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
  /** Absent for a person in no space, whose message makes one. */
  space?: string;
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
  const quote = useId();
  const [refused, setRefused] = useState(false);
  const [whole, setWhole] = useState(false);
  // The copy button selects what the box holds when it fails, which may be the start alone.
  useLayoutEffect(() => {
    if (refused && box.current)
      box.current.ownerDocument.getSelection()?.selectAllChildren(box.current);
  }, [refused]);
  return (
    <section className={styles.stack}>
      <p id={label}>
        {words.sentence}
        {space !== undefined && (
          <>
            {" and joins "}
            <bdi>{space}</bdi>
          </>
        )}
        .
      </p>
      {message ? (
        <>
          <div className={styles.message}>
            <blockquote aria-labelledby={label} dir="ltr" id={quote} ref={box}>
              {whole ? message : message.split("\n\n")[0]}
            </blockquote>
            <Disclosure open={whole} onOpenChange={setWhole}>
              <DisclosureTrigger aria-controls={quote} variant="inline">
                Show the whole message
              </DisclosureTrigger>
            </Disclosure>
          </div>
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
              if (result === "failed") setWhole(true);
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
