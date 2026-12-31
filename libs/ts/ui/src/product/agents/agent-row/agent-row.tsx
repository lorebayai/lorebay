"use client";

import { personInitials } from "../../shared/person-initials";
import { useTranslations } from "#translator";
import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import { ChevronRight } from "lucide-react";
import { useId, useRef, useState, type ReactNode } from "react";
import { IconButton } from "../../../primitives/icon-button";
import { Tag } from "../../../primitives/tag";
import { Tile, type TileProps } from "../../../primitives/tile";
import { partClassName } from "../../../styles/part-class-name";
import { AgentMark } from "../../shared/agent-mark";
import { StatusLabel, type StatusState } from "../../shared/status-label";
import { HarnessLogo, type HarnessProvenance } from "../harness-logo";
import {
  AgentActivity,
  type AgentActivityHour,
  type AgentUsagePart,
} from "./agent-activity";
import { AgentDecision, type AgentRowDecision } from "./agent-decision";
import { AgentRowMenu, type AgentRowActions } from "./agent-row-menu";
import styles from "./agent-row.module.css";

type AgentRowIdentity = {
  name: string;
  letter?: string;
  tone?: Exclude<TileProps["tone"], "inverse">;
  harness?: string;
  provenance?: HarnessProvenance;
  status: {
    state: StatusState<"agent">;
    who?: string;
    viewer?: string;
    since?: string;
  };
  statusContent?: ReactNode;
};

type AgentRowCommon = AgentRowIdentity & {
  age?: string;
  connection?: string;
};

type AgentRowRosterDetails = {
  task?: { title: string; key?: string };
  space?: string;
  decision?: AgentRowDecision;
  activity?: {
    hours: readonly AgentActivityHour[];
    scale: number;
    usage: readonly AgentUsagePart[];
    spaces: number;
    tools: number;
  };
};

type AgentRowRosterProps = {
  variant?: "roster";
  sample?: boolean;
  actions?: AgentRowActions;
  leaving?: boolean;
  onOpen?: never;
  openLabel?: never;
} & AgentRowRosterDetails;

type AgentRowPhoneProps = {
  variant: "phone";
  onOpen?: () => void;
  openLabel?: string;
  sample?: never;
  actions?: never;
  leaving?: never;
} & AgentRowRosterDetails;

type AgentRowWidgetProps = {
  variant: "widget";
  task?: ReactNode;
  activity?: ReactNode;
  decision?: ReactNode;
  connectionContent?: ReactNode;
  hideHarness?: boolean;
};

export type AgentRowProps = AgentRowCommon &
  (
    | ({ variant: "compact" } & Omit<PartProps<"li">, "children">)
    | ((AgentRowRosterProps | AgentRowPhoneProps | AgentRowWidgetProps) &
        Omit<PartProps<"div">, "children">)
  );

function Status({
  status,
  statusContent,
  age,
  connection,
}: Pick<AgentRowCommon, "status" | "statusContent" | "age" | "connection">) {
  return (
    <>
      {statusContent ?? <StatusLabel {...status} object="agent" />}
      {age && <span className={styles.age}>{age}</span>}
      {connection && <span className={styles.age}>{connection}</span>}
    </>
  );
}

function Identity({
  name,
  harness,
  provenance,
}: Pick<AgentRowIdentity, "name" | "harness" | "provenance">) {
  return (
    <span className={styles.identity}>
      <strong className={styles.name}>{name}</strong>
      {(harness !== undefined || provenance !== undefined) && (
        <HarnessLogo
          harness={harness}
          provenance={provenance}
          namedBy={name}
          className={styles.harness}
        />
      )}
    </span>
  );
}

function TaskTitle({ task }: { task: { title: string; key?: string } }) {
  return (
    <>
      {task.key && (
        <>
          <span className={styles.key}>{task.key}</span>{" "}
        </>
      )}
      {task.title}
    </>
  );
}

type MetaPart = { key: string; node: ReactNode };

function Meta({ parts }: { parts: readonly (MetaPart | false | undefined)[] }) {
  const shown = parts.filter((part): part is MetaPart => Boolean(part));
  if (!shown.length) return null;
  return (
    <p className={styles.meta}>
      {shown.map(({ key, node }) => (
        <span key={key} className={styles.metaPart}>
          {node}
        </span>
      ))}
    </p>
  );
}

export function AgentRow(props: AgentRowProps) {
  if (props.variant === "compact") {
    const {
      name,
      letter,
      tone,
      harness,
      provenance,
      age,
      status,
      statusContent,
      connection,
      render,
      className,
      variant,
      ...nativeProps
    } = props;
    return renderElement(
      "li",
      mergeProps(
        {
          className: partClassName(styles.compact, className),
          "data-variant": variant,
          children: (
            <>
              <AgentMark
                name={name}
                letter={letter}
                tone={tone}
                harness={harness}
                provenance={provenance}
                className={styles.compactIdentity}
              />
              <span className={styles.compactStatus}>
                <Status {...{ status, statusContent, age, connection }} />
              </span>
            </>
          ),
        },
        nativeProps,
      ),
      render,
    );
  }

  if (props.variant === "widget") {
    const {
      name,
      letter,
      tone,
      harness,
      provenance,
      age,
      status,
      statusContent,
      connection,
      task,
      activity,
      decision,
      connectionContent,
      hideHarness,
      render,
      className,
      variant,
      ...nativeProps
    } = props;
    return renderElement(
      "div",
      mergeProps(
        {
          className: partClassName(styles.widget, className),
          "data-variant": variant,
          children: (
            <>
              <Tile
                letter={letter ?? personInitials(name, 1)}
                tone={tone}
                size="sm"
              />
              <div className={styles.widgetLine}>
                <Identity
                  {...{ name }}
                  harness={hideHarness ? undefined : harness}
                  provenance={hideHarness ? undefined : provenance}
                />
                <span className={styles.status}>
                  <Status {...{ status, statusContent, age, connection }} />
                </span>
                {connectionContent}
                {task && <span className={styles.widgetTask}>{task}</span>}
              </div>
              {activity != null && (
                <div className={styles.widgetActivity}>{activity}</div>
              )}
              {decision != null && (
                <div className={styles.widgetDecision}>{decision}</div>
              )}
            </>
          ),
        },
        nativeProps,
      ),
      render,
    );
  }

  return <RosterRow {...props} />;
}

function RosterRow(
  props: AgentRowCommon &
    (AgentRowRosterProps | AgentRowPhoneProps) &
    Omit<PartProps<"div">, "children">,
) {
  const t = useTranslations();
  const {
    name,
    letter,
    tone,
    harness,
    provenance,
    status,
    statusContent,
    age,
    connection,
    task,
    space,
    decision,
    variant = "roster",
    className,
    render,
    activity,
    actions,
    sample,
    leaving,
    onOpen,
    openLabel,
    ...nativeProps
  } = props;
  const [answeredId, setAnsweredId] = useState<string>();
  const headlineId = useId();
  const decisionId = decision?.kind === "ask" ? decision.id : undefined;
  const answered = answeredId !== undefined && answeredId === decisionId;
  if (answeredId !== undefined && !answered) setAnsweredId(undefined);
  const statusRef = useRef<HTMLSpanElement>(null);
  const phone = props.variant === "phone";
  const question =
    decision?.kind === "ask" && !answered ? decision.question : undefined;
  const identity = <Identity {...{ name, harness, provenance }} />;
  const headline = question ?? (task && <TaskTitle task={task} />);
  const meta = (
    <Meta
      parts={[
        !!headline && { key: "identity", node: identity },
        !!question &&
          !!task && { key: "task", node: <TaskTitle task={task} /> },
        !!space && { key: "space", node: space },
      ]}
    />
  );
  const statusLine = (
    <span
      className={styles.status}
      data-answered={answered || undefined}
      ref={statusRef}
      tabIndex={-1}
    >
      {answered ? (
        <Status
          status={{ state: "working" }}
          age={t("ui.agents.agentRow.now")}
        />
      ) : (
        <Status {...{ status, statusContent, age, connection }} />
      )}
    </span>
  );
  return renderElement(
    "div",
    mergeProps(
      {
        className: partClassName(styles.roster, className),
        "data-variant": variant,
        "data-sample": sample || undefined,
        "data-leaving": leaving || undefined,
        children: (
          <>
            {sample && (
              <Tag className={styles.sampleTag}>
                {t("ui.agents.agentRow.sample")}
              </Tag>
            )}
            <Tile letter={letter ?? personInitials(name, 1)} tone={tone} />
            <div className={styles.main}>
              {statusLine}
              <p className={styles.headline} id={headlineId}>
                {headline ?? identity}
              </p>
              {meta}
              {activity && <AgentActivity name={name} {...activity} />}
              {decision && (
                <div className={styles.decisionSlot}>
                  <AgentDecision
                    name={name}
                    decision={decision}
                    questionId={headlineId}
                    onComplete={(id, restoreFocus) => {
                      setAnsweredId(id);
                      if (restoreFocus)
                        statusRef.current?.focus({ preventScroll: true });
                    }}
                  />
                </div>
              )}
            </div>
            {phone ? (
              <IconButton
                icon={ChevronRight}
                label={
                  openLabel ??
                  t("ui.agents.agentRow.open", { name: `\u2068${name}\u2069` })
                }
                size="touch"
                className={styles.open}
                onClick={onOpen}
                disabled={!onOpen}
              />
            ) : (
              !sample &&
              actions && <AgentRowMenu name={name} actions={actions} />
            )}
          </>
        ),
      },
      nativeProps,
    ),
    render,
  );
}
