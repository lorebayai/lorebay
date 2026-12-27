"use client";

import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import { ManualCopy } from "@lorebay/ui/manual-copy";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import { Copy } from "lucide-react";
import { useEffect, useState } from "react";

import { copyText } from "../../../shell/copy-text";
import type { RouteNavigation } from "../../../shell/route-navigation";
import { FailedTaskLink } from "./agent-status-task";
import type { AgentStatusTask } from "./model";

type CopyState =
  | { kind: "pending" | "copied" | "failed" }
  | { kind: "manual"; prompt: string };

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
