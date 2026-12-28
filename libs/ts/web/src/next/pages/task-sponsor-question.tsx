"use client";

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
  const [read, setRead] = useState<{
    draft: Draft;
    task: SponsorQuestionTask | null;
  }>();
  const visible = draft && find(draft.task.task_id);
  // Refreshing the list can replace its loaded pages with only the first page.
  const missing = listSnapshot && !visible && draft;
  const reread = useEffectEvent((task: string) =>
    readSponsorQuestionTask({ ...scope, task }),
  );

  useEffect(() => {
    if (!missing || missing.unavailable) return;
    let current = true;
    void reread(missing.task.task_id).then(
      (answer) => {
        if (!current) return;
        if (answer.ok) setRead({ draft: missing, task: answer.value });
        else if (
          answer.code === "not_found.generic" ||
          answer.code === "access.role_not_allowed"
        )
          setRead({ draft: missing, task: null });
      },
      () => undefined,
    );
    return () => {
      current = false;
    };
  }, [missing, listSnapshot]);

  const latest =
    visible ?? (read && read.draft === draft ? read.task : undefined);
  const eligible = (task: SponsorQuestionTask) =>
    reader && task.person_id !== reader && task.agent_name && isQuietTask(task);
  const changed =
    draft &&
    latest &&
    (draft.task.person_id !== latest.person_id ||
      draft.agentId !== latest.agent_id);
  if (draft && latest) {
    if (changed) {
      if (!draft.unavailable) setDraft({ ...draft, unavailable: true });
    } else if (
      latest.person !== draft.task.person ||
      latest.agent_name !== draft.task.agent_name
    ) {
      setDraft({ ...draft, task: latest });
    }
  }

  function label(task: SponsorQuestionTask) {
    return t("web.tasks.taskPage.askSponsorAboutAgent", {
      sponsor: task.person.split(" ")[0] ?? task.person,
      agent: task.agent_name ?? "",
    });
  }

  const shown = draft && (changed ? draft.task : (latest ?? draft.task));
  return {
    action: (task: SponsorQuestionTask) => {
      const agentId = task.agent_id;
      return eligible(task) && agentId ? (
        <SponsorQuestionAction
          size={phone ? "touch" : "md"}
          label={label(task)}
          receipt={
            receipt?.id === task.task_id
              ? t("web.tasks.taskPage.questionSentTo", receipt)
              : undefined
          }
          onClick={(event) => {
            setDraft({ task, agentId, trigger: event.currentTarget });
          }}
        />
      ) : undefined;
    },
    dialog: draft && shown && (
      <AskSponsorDialog
        phone={phone}
        sponsor={shown.person}
        subject={label(shown)}
        finalFocus={() => (draft.trigger.isConnected ? draft.trigger : null)}
        onClose={() => {
          setDraft(undefined);
        }}
        unavailable={
          draft.unavailable ||
          Boolean(changed) ||
          latest === null ||
          !eligible(shown)
        }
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
          } else if (answer.code === "task.state_invalid") {
            setDraft((current) => current && { ...current, unavailable: true });
          }
          return answer;
        }}
      />
    ),
  };
}
