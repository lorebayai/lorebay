"use client";

import { useTranslations } from "#translator";
import { AgentFace } from "@lorebay/ui/at-work-now";
import { Button } from "@lorebay/ui/button";
import { ManualCopy } from "@lorebay/ui/manual-copy";
import type { Translate } from "@lorebay/ui/messages";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import { Copy } from "lucide-react";
import { useEffect, useState } from "react";

import { copyText } from "../../../shell/copy-text";
import { ActionDialog } from "../../../shell/dialog-parts";
import type { RouteNavigation } from "../../../shell/route-navigation";
import { AgentPromptCopy } from "../join-prompt/join-view";
import { FailedTaskLink } from "./agent-status-task";
import type { AgentRecord, AgentStatusTask } from "./model";

type CopyState =
  | { kind: "pending" | "copied" | "failed" }
  | { kind: "manual"; prompt: string }
  | { kind: "sheet"; prompt: string };

export function pasteIntoTitle(t: Translate, tool?: string) {
  const cleaned = tool?.trim();
  return cleaned
    ? t("web.agentPages.agent.pasteIntoTool", { tool: cleaned })
    : t("web.agentPages.agent.pasteIntoToolUnknown");
}

export function FailedTaskCard({
  record,
  task,
  navigation,
  phone,
  offline,
  readPrompt,
  cardClassName,
  headingClassName,
  reasonClassName,
  actionsClassName,
}: {
  record: AgentRecord;
  task: AgentStatusTask & {
    title?: string;
    reason?: string;
    failedAt?: string;
  };
  navigation: RouteNavigation;
  phone: boolean;
  offline: boolean;
  readPrompt?: (task: string) => Promise<string>;
  cardClassName?: string;
  headingClassName?: string;
  reasonClassName?: string;
  actionsClassName?: string;
}) {
  const t = useTranslations();
  const [state, setState] = useState<CopyState>();
  const openSheet = async () => {
    if (!readPrompt) return;
    setState({ kind: "pending" });
    try {
      const prompt = await readPrompt(task.id);
      setState({ kind: "sheet", prompt });
    } catch {
      setState({ kind: "failed" });
    }
  };
  const title = task.title ?? task.key;
  const meta = t("web.agents.myAgents.failedTaskMeta", {
    agent: record.name,
    hasAge: task.failedAt ? "yes" : "no",
    age: task.failedAt ?? "",
  });
  return (
    <section
      className={cardClassName}
      aria-label={t("web.agents.myAgents.failedTaskHeading", { task: title })}
    >
      <div>
        <div className={headingClassName}>
          <AgentFace agent={record} size="quiet" />
          <div>
            <b>
              <i data-dot="failed" aria-hidden="true" />
              <FailedTaskLink task={task} navigation={navigation} />
            </b>
            <span>{meta}</span>
          </div>
        </div>
        {task.reason && (
          <p className={reasonClassName} dir="auto">
            {task.reason}
          </p>
        )}
        {state?.kind === "failed" && (
          <p role="alert">{t("web.agentPages.agent.promptLoadFailed")}</p>
        )}
      </div>
      {readPrompt && (
        <div className={actionsClassName}>
          <Button
            variant="secondary"
            size={phone ? "touch" : "md"}
            leadingIcon={Copy}
            disabled={offline}
            loading={state?.kind === "pending"}
            onClick={() => void openSheet()}
          >
            {t("web.agentPages.agent.copyPromptShort")}
          </Button>
        </div>
      )}
      {state?.kind === "sheet" && (
        <ActionDialog
          title={pasteIntoTitle(t, record.vendor)}
          backLabel={t("web.agentPages.agent.backToMyAgents")}
          phone={phone}
          onClose={() => {
            setState(undefined);
          }}
          actions={
            <AgentPromptCopy
              size={phone ? "touch" : "page-action"}
              variant="primary"
              text={state.prompt}
              label={t("web.agentPages.agent.copyPromptShort")}
            />
          }
        >
          <p style={{ whiteSpace: "pre-line" }}>{state.prompt}</p>
        </ActionDialog>
      )}
    </section>
  );
}

export function FailedRecovery({
  task,
  navigation,
  phone,
  offline,
  readPrompt,
}: {
  task: AgentStatusTask & { title?: string; reason?: string };
  navigation: RouteNavigation;
  phone: boolean;
  offline: boolean;
  readPrompt?: (task: string) => Promise<string>;
}) {
  const t = useTranslations();
  const [state, setState] = useState<CopyState>();
  const copied = state?.kind === "copied";
  useEffect(() => {
    if (!copied) return;
    const timer = setTimeout(() => {
      setState(undefined);
    }, 2000);
    return () => {
      clearTimeout(timer);
    };
  }, [copied]);

  const copy = async () => {
    if (!readPrompt) return;
    setState({ kind: "pending" });
    let prompt: string;
    try {
      prompt = await readPrompt(task.id);
    } catch {
      setState({ kind: "failed" });
      return;
    }
    try {
      await copyText(prompt);
      setState({ kind: "copied" });
    } catch {
      setState({ kind: "manual", prompt });
    }
  };
  return (
    <>
      <div>
        <FailedTaskLink task={task} navigation={navigation} />
        {task.reason && <p dir="auto">{task.reason}</p>}
      </div>
      {readPrompt && (
        <Button
          variant="ghost"
          size={phone ? "touch" : "lg"}
          leadingIcon={Copy}
          disabled={offline}
          loading={state?.kind === "pending"}
          successful={copied}
          successLabel={t("web.agentPages.agent.retryPromptCopied")}
          onClick={() => void copy()}
        >
          {t("web.agents.myAgents.copyRetryPrompt")}
        </Button>
      )}
      {state?.kind === "failed" && (
        <p role="alert">{t("web.agentPages.agent.promptLoadFailed")}</p>
      )}
      <VisuallyHidden role="status">
        {copied && t("web.agentPages.agent.retryPromptCopied")}
      </VisuallyHidden>
      {state?.kind === "manual" && (
        <ManualCopy
          value={state.prompt}
          label={t("web.agents.myAgents.retryPromptToCopy")}
        />
      )}
    </>
  );
}
