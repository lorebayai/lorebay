"use client";

import { personFirstName } from "@lorebay/ui/person-initials";
import { useTranslations } from "#translator";
import { useEffect, useEffectEvent, useState } from "react";
import type { SponsorQuestionTask } from "../../api/tasks";
import {
  AskSponsorDialog,
  SponsorQuestionAction,
} from "../../views/spaces/tasks/task-page/decision-dialogs";
import { askTaskSponsorAction, readSponsorQuestionTask } from "../actions/task";
import { isQuietTask } from "./tasks-data";

type Draft = {
  task: SponsorQuestionTask;
  agentId: string;
  trigger: HTMLElement;
  unavailable?: boolean;
};

function refreshDraft(draft: Draft, task: SponsorQuestionTask | null): Draft {
  if (draft.unavailable || task === draft.task) return draft;
  return task?.person_id === draft.task.person_id &&
    task.agent_id === draft.agentId
    ? { ...draft, task }
    : { ...draft, unavailable: true };
}

export function useTaskSponsorQuestion(
  phone: boolean,
  scope: { namespace: string; space: string },
  reader: string | undefined,
  find: (id: string) => SponsorQuestionTask | undefined,
  listSnapshot?: object,
) {
  const t = useTranslations();
  const [draft, setDraft] = useState<Draft>();
  const [receipt, setReceipt] = useState<{ id: string; sponsor: string }>();
  const visible = draft && find(draft.task.task_id);
  if (draft && visible && visible !== draft.task && !draft.unavailable)
    setDraft(refreshDraft(draft, visible));

  // Refreshing the list can replace its loaded pages with only the first page.
  const missing =
    listSnapshot && !visible && !draft?.unavailable
      ? draft?.task.task_id
      : undefined;
  const reread = useEffectEvent((task: string) =>
    readSponsorQuestionTask({ ...scope, task }),
  );

  useEffect(() => {
    if (!missing) return;
    let current = true;
    void reread(missing).then(
      (answer) => {
        if (!current) return;
        if (
          answer.ok ||
          answer.code === "not_found.generic" ||
          answer.code === "access.role_not_allowed"
        )
          setDraft((value) =>
            value?.task.task_id === missing
              ? refreshDraft(value, answer.ok ? answer.value : null)
              : value,
          );
      },
      () => undefined,
    );
    return () => {
      current = false;
    };
  }, [missing, listSnapshot]);

  const quietAgent = (task: SponsorQuestionTask) =>
    reader && isQuietTask(task) && task.agent_name;
  const eligible = (task: SponsorQuestionTask) =>
    task.person_id !== reader && task.agent_id && quietAgent(task);
  const sent = receipt && t("web.tasks.taskPage.questionSentTo", receipt);
  const sentTask = receipt && find(receipt.id);

  function label(task: SponsorQuestionTask) {
    return t("web.tasks.taskPage.askSponsorAboutAgent", {
      sponsor: personFirstName(task.person),
      agent: task.agent_name ?? "",
    });
  }

  return {
    prompt: (task: SponsorQuestionTask & { key: string }, link?: string) =>
      link && task.person_id === reader && quietAgent(task)
        ? t("web.tasks.taskPage.quietPrompt", { task: task.key, link })
        : undefined,
    receipt: sentTask && eligible(sentTask) ? undefined : sent,
    receiptFor: (id: string) => (receipt?.id === id ? sent : undefined),
    action: (
      task: SponsorQuestionTask,
      options?: {
        label?: string;
        variant?: "primary" | "secondary" | "ghost";
        size?: "md" | "lg" | "touch";
        ellipsis?: boolean;
        className?: string;
      },
    ) => {
      const agentId = task.agent_id;
      return eligible(task) && agentId ? (
        <SponsorQuestionAction
          size={options?.size ?? (phone ? "touch" : "md")}
          variant={options?.variant}
          ellipsis={options?.ellipsis}
          className={options?.className}
          label={options?.label ?? label(task)}
          receipt={receipt?.id === task.task_id ? sent : undefined}
          onClick={(event) => {
            setReceipt(undefined);
            setDraft({ task, agentId, trigger: event.currentTarget });
          }}
        />
      ) : undefined;
    },
    askLabel: (task: SponsorQuestionTask) =>
      t("web.tasks.taskPage.askSponsor", { sponsor: task.person }),
    openAsk: (task: SponsorQuestionTask, trigger: HTMLElement) => {
      if (eligible(task) && task.agent_id) {
        setReceipt(undefined);
        setDraft({ task, agentId: task.agent_id, trigger });
      }
    },
    canAsk: (task: SponsorQuestionTask) =>
      Boolean(eligible(task) && task.agent_id),
    dialog: draft && (
      <AskSponsorDialog
        phone={phone}
        sponsor={draft.task.person}
        subject={label(draft.task)}
        finalFocus={() => (draft.trigger.isConnected ? draft.trigger : null)}
        onClose={() => {
          setDraft(undefined);
        }}
        unavailable={draft.unavailable || !eligible(draft.task)}
        onSubmit={async (words, idempotencyKey) => {
          const { task_id: task, person_id } = draft.task;
          const answer = await askTaskSponsorAction({
            ...scope,
            task,
            words,
            idempotencyKey,
            expected: { person_id, agent_id: draft.agentId },
          });
          if (answer.ok) {
            if (answer.value) setReceipt({ id: task, sponsor: answer.value });
            setDraft(undefined);
          }
          return answer;
        }}
      />
    ),
  };
}
