"use client";

import { useTranslations } from "#translator";
import {
  Combobox,
  ComboboxContent,
  ComboboxEmpty,
  ComboboxInput,
  ComboboxItem,
  ComboboxList,
  ComboboxTrigger,
  ComboboxValue,
} from "@lorebay/ui/combobox";
import { OutcomeLine } from "@lorebay/ui/outcome-line";
import { useId, useState, type ReactNode } from "react";
import { forWhom, Name, TaskLink as Link, Who } from "./frame";
import { isReleased } from "../../../../capabilities";
import type { TaskFiling, TaskGoalOption, TaskView } from "./use-task";
import css from "./task-record.module.css";

export interface TaskRecord {
  created?: string;
  started?: string;
  ended?: string;
  attempt?: number;
  peopleSteppedIn?: readonly { who: string; words: string }[];
  related?: readonly { title: string; href: string; state: string }[];
}

function RecordRow({ label, value }: { label: string; value: ReactNode }) {
  return (
    <div>
      <dt>{label}</dt>
      <dd>{value}</dd>
    </div>
  );
}

function goalText(goal: TaskGoalOption) {
  return `${goal.key} · ${goal.title}`;
}

function GoalPicker({ filing, phone }: { filing: TaskFiling; phone: boolean }) {
  const t = useTranslations();
  const id = useId();
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const [anchor, setAnchor] = useState<HTMLButtonElement | null>(null);
  const { current, options } = filing;
  const unfiled = t("web.tasks.list.unfiled");
  const label = t("web.tasks.goalPicker.label");
  const items: { value: string; label: string; keywords?: string[] }[] = [
    { value: "unfiled", label: unfiled },
  ];
  if (current && !options.some((goal) => goal.id === current.id)) {
    items.push({
      value: current.id,
      label: goalText(current),
      keywords: [current.key, current.title],
    });
  }
  for (const goal of options) {
    items.push({
      value: goal.id,
      label: goalText(goal),
      keywords: [goal.key, goal.title],
    });
  }
  const selected = current?.id ?? "unfiled";
  const labelFor = (value: string) =>
    items.find((item) => item.value === value)?.label ?? unfiled;

  return (
    <div className={css.goalPicker}>
      <Combobox
        value={selected}
        open={open}
        onOpenChange={(next) => {
          if (filing.pending && next) return;
          setOpen(next);
          if (!next) setQuery("");
        }}
        query={query}
        onQueryChange={(next, details) => {
          if (details.reason === "input-change") setQuery(next);
        }}
        itemToLabel={labelFor}
        presentation={phone ? "sheet" : "auto"}
        onValueChange={(next) => {
          if (
            !filing.pending &&
            typeof next === "string" &&
            next !== selected
          ) {
            filing.onSelect(next);
          }
        }}
      >
        <ComboboxTrigger
          ref={setAnchor}
          className={css.goalTrigger}
          aria-label={label}
          aria-disabled={filing.pending || undefined}
          aria-busy={filing.pending || undefined}
          aria-describedby={filing.error ? `${id}-error` : undefined}
          aria-invalid={Boolean(filing.error) || undefined}
        >
          <span className={css.goalValue} dir="auto">
            <ComboboxValue />
          </span>
        </ComboboxTrigger>
        <ComboboxContent anchor={anchor} aria-label={label}>
          <ComboboxInput
            autoFocus
            aria-label={t("web.tasks.goalPicker.search")}
            placeholder={t("web.tasks.goalPicker.search")}
          />
          <ComboboxEmpty>{t("web.tasks.goalPicker.empty")}</ComboboxEmpty>
          <ComboboxList aria-label={label}>
            {items.map((item) => (
              <ComboboxItem
                key={item.value}
                value={item.value}
                label={item.label}
                keywords={item.keywords}
              >
                <span className={css.goalOption} dir="auto">
                  {item.label}
                </span>
              </ComboboxItem>
            ))}
          </ComboboxList>
        </ComboboxContent>
      </Combobox>
      {filing.error && (
        <OutcomeLine
          id={`${id}-error`}
          className={css.goalError}
          outcome={{ kind: "refused", message: filing.error }}
        />
      )}
    </div>
  );
}

export function TaskRecordFacts({ view }: { view: TaskView }) {
  const t = useTranslations();
  const { scene, taskRecord, filing } = view;
  const goal = scene.facts.find((fact) => fact.id === "goal");
  const unfiled = t("web.tasks.list.unfiled");
  const canPick =
    filing !== undefined &&
    !filing.readonly &&
    (filing.current !== null ||
      filing.options.length > 0 ||
      filing.error !== undefined ||
      filing.pending);
  const goalTextValue = goal?.href ? (
    <Link href={goal.href}>{goal.value}</Link>
  ) : (
    <span dir="auto">{goal?.value ?? unfiled}</span>
  );
  const goalValue = canPick ? (
    <GoalPicker filing={filing} phone={view.phone} />
  ) : filing?.error ? (
    <div className={css.goalPicker}>
      {goalTextValue}
      <OutcomeLine
        className={css.goalError}
        outcome={{ kind: "refused", message: filing.error }}
      />
    </div>
  ) : (
    goalTextValue
  );
  const showGoal =
    canPick ||
    Boolean(filing?.error) ||
    goal ||
    isReleased("goal_page", view.navigation.released);

  return (
    <>
      <RecordRow label="Task key" value={scene.key} />
      {showGoal && (
        <RecordRow label={t("web.tasks.goalPicker.label")} value={goalValue} />
      )}
      {taskRecord?.attempt !== undefined && taskRecord.attempt > 1 && (
        <RecordRow label="Attempt" value={taskRecord.attempt} />
      )}
      {taskRecord?.created && (
        <RecordRow label="Created" value={taskRecord.created} />
      )}
      {taskRecord?.started && (
        <RecordRow label="Started" value={taskRecord.started} />
      )}
      {taskRecord?.ended && (
        <RecordRow label="Ended" value={taskRecord.ended} />
      )}
      <RecordRow
        label="Works for"
        value={<Who name={scene.sponsor} words={forWhom(scene)} size="xs" />}
      />
    </>
  );
}

export function ResultRecord({ view }: { view: TaskView }) {
  const { scene, taskRecord } = view;
  const steps = taskRecord?.peopleSteppedIn;
  const { confidence } = view;
  const confidenceParts = [confidence?.level, confidence?.words]
    .map((part) => part?.trim())
    .filter(Boolean);
  const related = taskRecord?.related;
  return (
    <dl className={css.record}>
      <TaskRecordFacts view={view} />
      {scene.kind === "delivered" && scene.headline && (
        <div>
          <dt>Headline</dt>
          <dd>
            <Name name={scene.agent} harness={scene.harness} /> says{" "}
            <q>{scene.headline}</q>
          </dd>
        </div>
      )}
      {confidenceParts.length > 0 && (
        <div>
          <dt>Confidence</dt>
          <dd>
            <Name name={scene.agent} harness={scene.harness} /> says{" "}
            <q>{confidenceParts.join(". ")}</q>
          </dd>
        </div>
      )}
      {Boolean(steps?.length) && (
        <div>
          <dt>People stepped in</dt>
          <dd>
            <ul>
              {steps?.map(({ who, words }) => (
                <li key={words}>
                  <Who name={who} size="xs" /> <q>{words}</q>
                </li>
              ))}
            </ul>
          </dd>
        </div>
      )}
      {Boolean(related?.length) && (
        <div>
          <dt>Related tasks</dt>
          <dd>
            <ul>
              {related?.map(({ title, href, state }) => (
                <li key={href}>
                  <Link
                    href={href}
                    onClick={(event) => {
                      if (
                        event.button !== 0 ||
                        event.ctrlKey ||
                        event.metaKey ||
                        event.shiftKey ||
                        event.altKey
                      )
                        return;
                      event.preventDefault();
                      view.navigate(href);
                    }}
                  >
                    {title}
                  </Link>{" "}
                  <span>· {state}</span>
                </li>
              ))}
            </ul>
          </dd>
        </div>
      )}
    </dl>
  );
}
