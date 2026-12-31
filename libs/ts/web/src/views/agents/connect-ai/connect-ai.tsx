"use client";

import { useTranslations } from "#translator";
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
import { SetupCard } from "@lorebay/ui/setup-card";
import { ManualCopy } from "@lorebay/ui/manual-copy";
import { Check, X } from "lucide-react";
import { useId, useRef, useState, type ReactNode } from "react";

import { PageListState } from "../../../shell/state-view";
import { CopyValue } from "../join-prompt/copy-value";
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
};

/** The first card of a person whose AI isn't connected yet. */
export function ConnectAiCard({
  organization,
  tools,
  phone,
  address,
  offline,
  onChoose,
  line,
  solo,
  headingLevel,
  title,
  description,
  prompt,
  space,
  goalHref,
  next,
}: {
  organization?: string;
  tools: readonly ConnectTool[];
  phone: boolean;
  address: string;
  offline?: boolean;
  onChoose: (id: string) => void;
  line?: ReactNode;
  solo?: boolean;
  headingLevel?: 1 | 2;
  title?: ReactNode;
  description?: ReactNode;
  prompt?: string;
  space?: string;
  goalHref?: string;
  next?: Parameters<typeof ConnectedNextStep>[0];
}) {
  const t = useTranslations();
  const addressCopy = phone && (
    <CopyValue
      value={address}
      label={t("web.connectAi.join.copyAddress")}
      phone
      offline={offline}
    />
  );
  return (
    <SetupCard
      solo={solo}
      headingLevel={headingLevel ?? 2}
      size={phone ? "S" : "M"}
      title={
        title ??
        t.rich("web.connectAi.card.title", {
          hasOrg: organization !== undefined ? "yes" : "no",
          organization: organization ?? "",
          v: (chunks) => <bdi>{chunks}</bdi>,
        })
      }
      description={
        description ??
        (phone ? (
          <>
            {t("web.connectAi.card.phoneHint")}
            {!solo && addressCopy}
          </>
        ) : (
          t("web.connectAi.card.body")
        ))
      }
      step={next ? "join" : "connect"}
      data={{
        tool: next?.label ?? t("web.connectAi.card.yourAi"),
        space: next ? "" : (space ?? ""),
        agent: "",
      }}
      tools={tools}
      onSelectTool={onChoose}
      joinPrompt={prompt}
      joinContent={next && <ConnectedNextStep {...next} />}
      offline={offline}
      goalHref={goalHref}
      moreContent={solo ? addressCopy : undefined}
      setupCardLine={line}
    />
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
  const t = useTranslations();
  const field = useRef<HTMLQuoteElement>(null);
  const connectedLine = useRef<HTMLParagraphElement>(null);
  const line = useId();
  const [refused, setRefused] = useState(false);
  const size = phone ? "touch" : "lg";
  const words =
    tool === "claude-code" || tool === "antigravity"
      ? t("web.connectAi.card.connectedReturn", { label })
      : tool === "codex"
        ? t("web.connectAi.join.codexConnected")
        : t("web.connectAi.card.connectedPaste", {
            isOther: tool === "other" ? "yes" : "no",
            label,
          });
  const text =
    tool === "codex"
      ? message
      : tool === "claude-code" || tool === "antigravity"
        ? undefined
        : prompt;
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
            label={
              tool === "codex"
                ? t("web.connectAi.join.copyMessageAgain")
                : t("web.connectAi.card.copy")
            }
            variant={secondary ? "secondary" : "primary"}
            size={size}
            disabled={offline}
          />
          {tool === "codex" && refused && (
            <ManualCopy
              value={text}
              label={t("web.connectAi.card.messageToCopyByHand")}
            />
          )}
        </>
      )}
      <Disclosure className={styles.ways}>
        {again !== undefined && (
          <CopyButton
            className={styles.again}
            text={again}
            label={t("web.connectAi.join.copyMessageAgain")}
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
          {t("web.connectAi.join.connectAnotherTool")}
        </DisclosureTrigger>
        {again !== undefined && refused && (
          <div className={styles.below}>
            <ManualCopy
              value={again}
              label={t("web.connectAi.card.messageToCopyByHand")}
            />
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
  const t = useTranslations();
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
          <DialogTitle>
            {t("web.connectAi.card.stepsTitle", { label })}
          </DialogTitle>
          <IconButton
            label={t("web.connectAi.card.close")}
            icon={X}
            onClick={onClose}
          />
        </DialogHeader>
        <DialogBody className={styles.body}>{children}</DialogBody>
      </DialogContent>
    </Dialog>
  );
}

/** A read of the chosen tool that failed, with its retry. */
export function ConnectAiFailed({
  phone,
  offline,
  onRetry,
}: {
  phone: boolean;
  offline?: boolean;
  onRetry: () => void;
}) {
  const t = useTranslations();
  return (
    <div className={styles.next}>
      <p role="alert">
        {t("web.connectAi.control.readError", { brand: t("brand") })}
      </p>
      <Button
        size={phone ? "touch" : "lg"}
        disabled={offline}
        onClick={onRetry}
      >
        {t("web.connectAi.status.tryAgain")}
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
  title,
  agent,
  space,
  href,
}: {
  title?: ReactNode;
  /** Absent where several agents or spaces share the line. */
  agent?: string;
  space?: string;
  /** Absent where the page it would open isn't released. */
  href?: string;
}) {
  const t = useTranslations();
  const one = agent !== undefined && space !== undefined;
  return (
    <PageListState
      title={title ?? t("web.connectAi.card.nothingWaiting")}
      line={
        one
          ? t.rich("web.connectAi.card.agentWorksIn", {
              agent,
              space,
              aName: (chunks) => <bdi>{chunks}</bdi>,
              sName: (chunks) => <bdi>{chunks}</bdi>,
            })
          : t("web.connectAi.card.agentsQuestions")
      }
      action={
        href
          ? {
              label: one
                ? t("web.connectAi.card.openSpace", {
                    space: `\u2068${space}\u2069`,
                  })
                : t("web.connectAi.card.myAgents"),
              href,
            }
          : undefined
      }
    />
  );
}
