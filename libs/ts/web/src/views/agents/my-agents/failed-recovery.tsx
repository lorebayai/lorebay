"use client";

import { useTranslations } from "#translator";
import { AgentFace } from "@lorebay/ui/at-work-now";
import { Button } from "@lorebay/ui/button";
import type { Translate } from "@lorebay/ui/messages";
import { Copy } from "lucide-react";
import { useState } from "react";

import { ActionDialog, DialogDone } from "../../../shell/dialog-parts";
import type { RouteNavigation } from "../../../shell/route-navigation";
import { AgentPromptCopy } from "../join-prompt/join-view";
import { FailedTaskLink } from "./agent-status-task";
import type { AgentRecord, AgentStatusTask } from "./model";

type CopyState =
  { kind: "pending" | "failed" } | { kind: "sheet"; prompt: string };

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
  mainClassName,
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
  mainClassName?: string;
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
  const heading = t("web.agents.myAgents.failedTaskHeading", {
    task: task.title ?? task.key,
  });
  const meta = t("web.agents.myAgents.failedTaskMeta", {
    agent: record.name,
    hasAge: task.failedAt ? "yes" : "no",
    age: task.failedAt ?? "",
  });
  return (
    <section className={cardClassName} aria-label={heading}>
      <div className={mainClassName}>
        <div className={headingClassName}>
          <AgentFace agent={record} size="quiet" />
          <div>
            <b>
              <i data-dot="failed" aria-hidden="true" />
              <FailedTaskLink
                task={{ ...task, title: heading }}
                navigation={navigation}
                variant="inline"
              />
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
            <>
              <AgentPromptCopy
                size={phone ? "touch" : "page-action"}
                variant="primary"
                text={state.prompt}
                label={t("web.agentPages.agent.copyPromptShort")}
              />
              {phone && <DialogDone variant="ghost" />}
            </>
          }
        >
          <p style={{ whiteSpace: "pre-line" }}>{state.prompt}</p>
        </ActionDialog>
      )}
    </section>
  );
}
