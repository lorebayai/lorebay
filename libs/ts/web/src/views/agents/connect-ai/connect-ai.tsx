"use client";

import { Button } from "@lorebay/ui/button";
import { Card } from "@lorebay/ui/card";
import { CopyButton } from "@lorebay/ui/copy-button";
import {
  Dialog,
  DialogBackdrop,
  DialogBody,
  DialogContent,
  DialogHeader,
  DialogTitle,
} from "@lorebay/ui/dialog";
import {
  Disclosure,
  DisclosurePanel,
  DisclosureTrigger,
} from "@lorebay/ui/disclosure";
import { IconButton } from "@lorebay/ui/icon-button";
import { ManualCopy } from "@lorebay/ui/manual-copy";
import { Check, X } from "lucide-react";
import { useId, useRef, useState, type ReactNode } from "react";

import { PageListState } from "../../../shell/state-view";
import { CopyValue } from "../join-prompt/copy-value";
import { messageWords } from "../join-prompt/connect-message";
import {
  JoinPromptPreview,
  OfferedPlugin,
  ToolList,
  type PluginOffer,
} from "../join-prompt/join-view";
import styles from "./connect-ai.module.css";

export type ConnectTool = {
  id: string;
  label: string;
  kind: "chat" | "message" | "other";
};

/** The first card of a person whose AI isn't connected yet. */
export function ConnectAiCard({
  organization,
  tools,
  phone,
  address,
  offline = false,
  onChoose,
  line,
}: {
  /** Named in the title where the namespace is an org. */
  organization?: string;
  tools: readonly ConnectTool[];
  phone: boolean;
  /** This page's address, shown on a phone to open on a computer. */
  address: string;
  offline?: boolean;
  onChoose: (id: string) => void;
  /** A server's own line under the card. */
  line?: ReactNode;
}) {
  const heading = useId();
  return (
    <div className={styles.wrap}>
      <Card
        render={<section />}
        className={styles.card}
        aria-labelledby={heading}
      >
        <h2 className={styles.title} id={heading}>
          Connect your AI
          {organization !== undefined && (
            <>
              {" to "}
              <bdi>{organization}</bdi>
            </>
          )}
        </h2>
        <p>
          It keeps your tasks and notes here, and asks you when it needs a
          decision.
        </p>
        {phone && (
          <>
            <p className={styles.hint}>
              Easiest on the computer where you use your AI. Open this address
              there. Come back here when it&rsquo;s connected.
            </p>
            <CopyValue value={address} label="Copy address" phone />
          </>
        )}
        <ToolList
          tools={tools}
          phone={phone}
          rows={phone}
          offline={offline}
          onToolChange={onChoose}
        />
      </Card>
      {line}
    </div>
  );
}

/** What a connected tool has its person do next. */
export function ConnectedNextStep({
  tool,
  label,
  message,
  prompt,
  phone,
  offline = false,
  tools,
  onChoose,
  plugin,
  secondary = false,
}: {
  tool: string;
  label: string;
  /** Claude Code's or Codex's message, to paste again. */
  message?: string;
  /** What any other tool is given to paste. */
  prompt?: string;
  phone: boolean;
  offline?: boolean;
  tools: readonly ConnectTool[];
  onChoose: (id: string) => void;
  plugin?: PluginOffer;
  /** A banner above holds the page's primary action. */
  secondary?: boolean;
}) {
  const field = useRef<HTMLQuoteElement>(null);
  const connectedLine = useRef<HTMLParagraphElement>(null);
  const line = useId();
  const [refused, setRefused] = useState(false);
  const size = phone ? "touch" : "lg";
  const words =
    tool === "antigravity"
      ? "Antigravity is connected. Go back to it and say what you want to work on."
      : tool === "claude-code" || tool === "codex"
        ? messageWords[tool].connected
        : `${tool === "other" ? "Your tool" : label} is connected. Paste this into it.`;
  const text =
    tool === "codex"
      ? message
      : tool === "claude-code" || tool === "antigravity"
        ? undefined
        : prompt;
  // Claude Code's line has nothing under it, so its message stays one click away.
  const again = tool === "claude-code" ? message : undefined;
  return (
    <div className={styles.next}>
      <p
        className={styles.connected}
        id={line}
        ref={connectedLine}
        tabIndex={-1}
        role="status"
      >
        <Check size={18} aria-hidden="true" />
        {words}
      </p>
      {text !== undefined && (
        <>
          {tool !== "codex" && (
            <JoinPromptPreview previewRef={field} labelledBy={line}>
              {text}
            </JoinPromptPreview>
          )}
          <CopyButton
            text={text}
            selectionRef={tool === "codex" ? undefined : field}
            persistFailure
            // ManualCopy reads its own refusal for Codex, whose message the page doesn't show.
            failureAnnouncement={tool === "codex" ? "" : undefined}
            onResult={(result) => {
              setRefused(result === "failed");
            }}
            label={tool === "codex" ? "Copy the message again" : "Copy"}
            variant={secondary ? "secondary" : "primary"}
            size={size}
            disabled={offline}
          />
          {tool === "codex" && refused && (
            <ManualCopy value={text} label="Message to copy by hand" />
          )}
        </>
      )}
      <Disclosure className={styles.ways}>
        {again !== undefined && (
          <CopyButton
            className={styles.again}
            text={again}
            label="Copy the message again"
            variant="ghost"
            persistFailure
            failureAnnouncement=""
            onResult={(result) => {
              setRefused(result === "failed");
            }}
            disabled={offline}
          />
        )}
        <DisclosureTrigger variant="inline" className={styles.another}>
          Connect another tool
        </DisclosureTrigger>
        {again !== undefined && refused && (
          <div className={styles.below}>
            <ManualCopy value={again} label="Message to copy by hand" />
          </div>
        )}
        <DisclosurePanel className={styles.choice}>
          <div>
            <ToolList
              tools={tools}
              phone={phone}
              rows={phone}
              offline={offline}
              onToolChange={onChoose}
            />
          </div>
        </DisclosurePanel>
      </Disclosure>
      {plugin && (
        <div className={styles.offer}>
          <OfferedPlugin
            plugin={plugin}
            phone={phone}
            offline={offline}
            returnFocus={connectedLine}
          />
        </div>
      )}
    </div>
  );
}

/** The chosen tool's steps, in a dialog or a phone sheet. */
export function ConnectAiSteps({
  label,
  phone,
  open,
  onClose,
  children,
}: {
  label: string;
  phone: boolean;
  open: boolean;
  onClose: () => void;
  children: ReactNode;
}) {
  return (
    <Dialog
      open={open}
      presentation={phone ? "sheet" : "dialog"}
      onOpenChange={(next) => {
        if (!next) onClose();
      }}
    >
      <DialogBackdrop />
      <DialogContent layout="divided" initialFocus="content">
        <DialogHeader>
          <DialogTitle>Connect {label}</DialogTitle>
          <IconButton label="Close" icon={X} onClick={onClose} />
        </DialogHeader>
        <DialogBody className={styles.body}>{children}</DialogBody>
      </DialogContent>
    </Dialog>
  );
}

/** A read of the chosen tool that failed, with its retry. */
export function ConnectAiFailed({
  phone,
  onRetry,
}: {
  phone: boolean;
  onRetry: () => void;
}) {
  return (
    <div className={styles.next}>
      <p role="alert">
        Lorebay couldn&rsquo;t check that tool right now. Try again.
      </p>
      <Button size={phone ? "touch" : "lg"} onClick={onRetry}>
        Try again
      </Button>
    </div>
  );
}

/** The next step in place of the card, once a tool is connected. */
export function ConnectedNextCard(
  props: Parameters<typeof ConnectedNextStep>[0],
) {
  return (
    <Card className={styles.card}>
      <ConnectedNextStep {...props} />
    </Card>
  );
}

/** An empty Inbox once an agent works in a space. */
export function AgentsAtWork({
  agent,
  space,
  href,
}: {
  /** Absent where several agents or spaces share the line. */
  agent?: string;
  space?: string;
  /** Absent where the page it would open isn't released. */
  href?: string;
}) {
  const one = agent !== undefined && space !== undefined;
  return (
    <PageListState
      title="Nothing is waiting on you"
      line={
        one ? (
          <>
            <bdi>{agent}</bdi> works in <bdi>{space}</bdi>. Its questions and
            approvals will show here.
          </>
        ) : (
          "Your agents’ questions and approvals will show here."
        )
      }
      action={
        href ? { label: one ? `Open ${space}` : "My agents", href } : undefined
      }
    />
  );
}
