"use client";

import { useTranslations } from "#translator";
import { CopyButton } from "@lorebay/ui/copy-button";
import {
  Disclosure,
  DisclosurePanel,
  DisclosureTrigger,
} from "@lorebay/ui/disclosure";
import type { Translate } from "@lorebay/ui/messages";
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

export function showMessageLabel(t: Translate, tool: MessageToolId): string {
  switch (tool) {
    case "claude-code":
      return t("web.connectAi.join.claudeCodeShowMessage");
    case "codex":
      return t("web.connectAi.join.codexShowMessage");
    case "antigravity":
      return t("web.connectAi.join.antigravityShowMessage");
  }
}

function messageSentence(
  t: Translate,
  tool: MessageToolId,
  space?: string,
): ReactNode {
  const brand = t("brand");
  const values = {
    brand,
    hasSpace: space !== undefined ? "yes" : "no",
    space: space ?? "",
    v: (chunks: ReactNode) => <bdi>{chunks}</bdi>,
  };
  switch (tool) {
    case "claude-code":
      return t.rich("web.connectAi.join.claudeCodeSentence", values);
    case "codex":
      return t.rich("web.connectAi.join.codexSentence", values);
    case "antigravity":
      return t.rich("web.connectAi.join.antigravitySentence", values);
  }
}

function messageSteps(t: Translate, tool: MessageToolId): readonly string[] {
  switch (tool) {
    case "claude-code":
      return [
        t("web.connectAi.join.claudeCodeStep1"),
        t("web.connectAi.join.claudeCodeStep2"),
        t("web.connectAi.join.claudeCodeStep3"),
      ];
    case "codex":
      return [
        t("web.connectAi.join.codexStep1"),
        t("web.connectAi.join.codexStep2"),
        t("web.connectAi.join.codexStep3"),
      ];
    case "antigravity":
      return [
        t("web.connectAi.join.antigravityStep1"),
        t("web.connectAi.join.antigravityStep2"),
        t("web.connectAi.join.antigravityStep3"),
      ];
  }
}

function messageDone(t: Translate, tool: MessageToolId): string {
  switch (tool) {
    case "claude-code":
      return t("web.connectAi.join.claudeCodeDone");
    case "codex":
      return t("web.connectAi.join.codexDone");
    case "antigravity":
      return t("web.connectAi.join.antigravityDone");
  }
}

function isMac(): boolean {
  return (
    typeof navigator !== "undefined" &&
    /mac/iu.test(navigator.platform || navigator.userAgent)
  );
}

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
  const t = useTranslations();
  const label = useId();
  const box = useRef<HTMLQuoteElement>(null);
  const quote = useId();
  const [refused, setRefused] = useState(false);
  const [whole, setWhole] = useState(false);
  // The copy button selects what the box holds when it fails, so expand first.
  useLayoutEffect(() => {
    if (refused && whole && box.current)
      box.current.ownerDocument.getSelection()?.selectAllChildren(box.current);
  }, [refused, whole]);
  const lead =
    tool === "antigravity"
      ? messageSentence(t, tool, space)
      : t("web.connectAi.join.messagePasteHint", {
          tool: tool === "codex" ? "Codex" : "Claude Code",
        });
  return (
    <section className={styles.stack}>
      <p id={label} className={styles.lead}>
        {lead}
      </p>
      {message ? (
        <>
          <Disclosure open={whole} onOpenChange={setWhole}>
            <DisclosureTrigger variant="line" aria-controls={quote}>
              {t("web.connectAi.join.readTheMessage")}
            </DisclosureTrigger>
            <DisclosurePanel>
              <div className={styles.message}>
                <blockquote
                  aria-labelledby={label}
                  dir="ltr"
                  id={quote}
                  ref={box}
                >
                  {message}
                </blockquote>
              </div>
            </DisclosurePanel>
          </Disclosure>
          <CopyButton
            className={styles.wide}
            text={message}
            selectionRef={box}
            persistFailure
            label={
              connected
                ? t("web.connectAi.join.copyMessageAgain")
                : t("web.connectAi.join.copyMessage")
            }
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
            <p className={styles.hint} role="status">
              {t(
                isMac()
                  ? "web.connectAi.join.promptCopyFailedMac"
                  : "web.connectAi.join.promptCopyFailed",
              )}
            </p>
          )}
        </>
      ) : (
        <Spinner size="md" label={t("web.connectAi.status.gettingMessage")} />
      )}
      {!connected && tool === "antigravity" && (
        <ol className={styles.instructions}>
          {messageSteps(t, tool).map((step) => (
            <li key={step}>{step}</li>
          ))}
        </ol>
      )}
      {status}
      {byHand && (
        <Disclosure>
          <DisclosureTrigger variant="line">
            {t("web.connectAi.join.doItByHand")}
          </DisclosureTrigger>
          <DisclosurePanel>
            <ConnectSteps step={byHand} onCopy={onCopied} />
          </DisclosurePanel>
        </Disclosure>
      )}
      {shown && <p className={styles.hint}>{messageDone(t, tool)}</p>}
    </section>
  );
}
