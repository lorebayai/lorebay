"use client";

import { useTranslations } from "#translator";
import { KeyRound, Lock, UserRound, type LucideIcon } from "lucide-react";
import { useState, type ReactNode } from "react";
import { useFormats } from "../../../format";
import { Icon } from "../../../icon";
import {
  Avatar,
  AvatarFallback,
  AvatarImage,
} from "../../../primitives/avatar";
import { Button } from "../../../primitives/button";
import { cx } from "../../../styles/cx";
import { AgentMark, type AgentMarkProps } from "../agent-mark";
import { personInitials } from "../person-initials";
import type { ChangeSummaryRecipient } from "./change-summary-data";
import styles from "./change-summary.module.css";
import { LossRows, type LossRowItem } from "./loss-rows";

export type ChangeSummaryHandoffRow = {
  id: string;
  icon: LucideIcon;
  label: ReactNode;
  control: ReactNode;
  note?: ReactNode;
};

export type ChangeSummaryAgent = Pick<
  AgentMarkProps,
  "name" | "harness" | "tone"
> & { id: string };

export type ChangeSummaryGroup = {
  id: string;
  heading: ReactNode;
  face?: ReactNode;
  items: readonly LossRowItem[];
  muted?: boolean;
};

export type ChangeSummaryProps = {
  groups?: readonly ChangeSummaryGroup[];
  passesOn?: {
    recipients?: readonly ChangeSummaryRecipient[];
    handoffs?: readonly ChangeSummaryHandoffRow[];
    otherOwner?: string;
    summary?: ReactNode;
  };
  stops?: {
    agents?: readonly ChangeSummaryAgent[];
    agentWork?: readonly string[];
    counts?: readonly string[];
    accessLine?: string;
  };
  goneForGood?: { text: ReactNode; action?: ReactNode };
  stays?: string;
  headingLevel?: "h2" | "h3";
};

const agentLimit = 5;
const focusRevealed = (item: HTMLElement | null) => {
  item?.focus();
};
const itemOrder = { space: 0, private_spaces: 0, goal: 1, requests: 2 };

function ExpandableItems<T>({
  items,
  limit,
  renderItem,
}: {
  items: readonly T[];
  limit: number;
  renderItem: (item: T, focus: boolean) => ReactNode;
}) {
  const t = useTranslations();
  const [expanded, setExpanded] = useState(false);
  return (
    <>
      {(expanded ? items : items.slice(0, limit)).map((item, index) =>
        renderItem(item, expanded && index === limit),
      )}
      {!expanded && items.length > limit && (
        <Button
          className={styles.more}
          variant="ghost"
          size="sm"
          onClick={() => {
            setExpanded(true);
          }}
        >
          {t("ui.shared.changeSummary.more", { count: items.length - limit })}
        </Button>
      )}
    </>
  );
}

function Recipient({
  recipient: { person, items },
  recipients,
}: {
  recipient: ChangeSummaryRecipient;
  recipients: readonly ChangeSummaryRecipient[];
}) {
  const t = useTranslations();
  const sameName = recipients.filter(
    ({ person: other }) =>
      !other.isYou && other.id !== person.id && other.name === person.name,
  );
  const context = sameName.some(
    ({ person: other }) => other.username === person.username,
  )
    ? person.organization
    : person.username && `@${person.username}`;
  const ordered = [...items].sort(
    (a, b) =>
      Number(Boolean(b.gainsAccess)) - Number(Boolean(a.gainsAccess)) ||
      itemOrder[a.kind] - itemOrder[b.kind],
  );
  const personLabel = person.isYou
    ? t("ui.shared.changeSummary.you")
    : person.name;
  const privateSpace = t("ui.shared.changeSummary.privateSpace");
  const canRead = t("ui.shared.changeSummary.canRead");
  const newAccess = t("ui.shared.changeSummary.newAccess");
  const spaces = new Set(
    items.filter((item) => item.kind === "space").map((item) => item.spaceId),
  );
  return (
    <div className={styles.row}>
      <div className={styles.identity}>
        <Avatar aria-hidden="true">
          {person.photo && <AvatarImage src={person.photo} alt="" />}
          <AvatarFallback>
            {person.name ? (
              personInitials(person.name).toUpperCase()
            ) : (
              <Icon icon={UserRound} />
            )}
          </AvatarFallback>
        </Avatar>
        <span>
          <strong>
            <bdi>{personLabel}</bdi>
          </strong>
          {!person.isYou && sameName.length > 0 && context && (
            <>
              {" "}
              <bdi className={styles.muted}>({context})</bdi>
            </>
          )}
        </span>
      </div>
      <div className={styles.items}>
        <ExpandableItems
          items={ordered}
          limit={Math.max(3, items.filter((item) => item.gainsAccess).length)}
          renderItem={(item, focus) => (
            <div
              key={item.id}
              tabIndex={focus ? -1 : undefined}
              ref={focus ? focusRevealed : undefined}
              className={styles.item}
            >
              {item.isPrivate && (
                <Icon
                  icon={Lock}
                  label={item.kind === "space" ? privateSpace : undefined}
                  className={item.gainsAccess ? styles.warning : undefined}
                />
              )}
              <bdi>{item.label}</bdi>
              {item.gainsAccess && (
                <span className={styles.warning}>
                  {item.kind === "space" ? canRead : newAccess}
                </span>
              )}
              {item.spaceName &&
                (!item.spaceId || !spaces.has(item.spaceId)) && (
                  <bdi className={styles.muted}>{item.spaceName}</bdi>
                )}
            </div>
          )}
        />
      </div>
    </div>
  );
}

export function ChangeSummary(props: ChangeSummaryProps) {
  if (props.groups) {
    const Heading = props.headingLevel ?? "h3";
    return (
      <div className={styles.groups} data-slot="change-summary-groups">
        {props.groups.map(({ id, heading, face, items, muted }) => (
          <section
            key={id}
            className={styles.group}
            data-muted={muted || undefined}
          >
            <div className={styles.groupHeading}>
              {face != null && <span className={styles.groupFace}>{face}</span>}
              <Heading>{heading}</Heading>
            </div>
            <LossRows items={items} compact />
          </section>
        ))}
      </div>
    );
  }
  return <LegacyChangeSummary {...props} />;
}

function LegacyChangeSummary({
  passesOn,
  stops,
  goneForGood,
  stays,
  headingLevel: Heading = "h3",
}: ChangeSummaryProps) {
  const t = useTranslations();
  const format = useFormats();
  const hasNewAccess = ({ items }: ChangeSummaryRecipient) =>
    items.some((item) => item.kind === "space" && item.gainsAccess);
  const recipients = (passesOn?.recipients ?? []).toSorted(
    (a, b) => Number(hasNewAccess(b)) - Number(hasNewAccess(a)),
  );
  const hasStructuredHandoffs = Boolean(
    recipients.length || passesOn?.handoffs?.length || passesOn?.otherOwner,
  );
  const agents = stops?.agents ?? [];
  const [single] = agents;
  const counts = stops?.counts ?? [];
  const mark = ({ name, harness, tone }: ChangeSummaryAgent) => (
    <AgentMark
      name={name}
      harness={harness || undefined}
      tone={tone}
      badge="corner"
    />
  );
  return (
    <div className={styles.summary}>
      {(hasStructuredHandoffs || passesOn?.summary) && (
        <section className={hasStructuredHandoffs ? undefined : styles.row}>
          <Heading>{t("ui.shared.changeSummary.passesOn")}</Heading>
          {passesOn?.summary && <span>{passesOn.summary}</span>}
          {recipients.map((recipient) => (
            <Recipient
              key={recipient.person.id}
              recipient={recipient}
              recipients={recipients}
            />
          ))}
          {passesOn?.handoffs?.map(({ id, icon, label, control, note }) => (
            <div key={id}>
              <div className={cx(styles.row, styles.handoff)}>
                <span className={styles.identity}>
                  <Icon icon={icon} />
                  {label}
                </span>
                <div>{control}</div>
              </div>
              {note && <div className={styles.handoffNote}>{note}</div>}
            </div>
          ))}
          {passesOn?.otherOwner && (
            <div className={cx(styles.row, styles.muted)}>
              <span className={styles.identity}>
                <span className={styles.mark}>
                  <Icon icon={Lock} />
                </span>
                {t("ui.shared.changeSummary.otherOwner")}
              </span>
              <span className={styles.indent}>{passesOn.otherOwner}</span>
            </div>
          )}
        </section>
      )}
      {(agents.length > 0 || counts.length > 0 || stops?.accessLine) && (
        <section>
          <Heading>{t("ui.shared.changeSummary.stops")}</Heading>
          {agents.length === 1 && single ? (
            <div className={cx(styles.row, styles.agentRow)}>
              {mark(single)}
              <div className={styles.items}>
                {stops?.agentWork?.map((line) => (
                  <span key={line}>{line}</span>
                ))}
              </div>
            </div>
          ) : (
            agents.length > 1 && (
              <div className={styles.strip}>
                <ExpandableItems
                  items={agents}
                  limit={agentLimit}
                  renderItem={(agent, focus) => (
                    <span
                      key={agent.id}
                      tabIndex={focus ? -1 : undefined}
                      ref={focus ? focusRevealed : undefined}
                    >
                      {mark(agent)}
                    </span>
                  )}
                />
              </div>
            )
          )}
          {counts.length > 0 && (
            <>
              <div className={styles.counts}>
                {counts.map((line) => (
                  <span key={line}>{line}</span>
                ))}
              </div>
              <span className={styles.phoneCounts}>
                {t("ui.shared.changeSummary.countSentence", {
                  work: format.list(counts, "and"),
                })}
              </span>
            </>
          )}
          {stops?.accessLine && (
            <div className={cx(styles.row, styles.muted)}>
              <span className={cx(styles.identity, styles.access)}>
                <span className={styles.mark}>
                  <Icon icon={KeyRound} />
                </span>
                {t("ui.shared.changeSummary.access")}
              </span>
              <span>{stops.accessLine}</span>
            </div>
          )}
        </section>
      )}
      {goneForGood && (
        <section className={styles.row}>
          <Heading>{t("ui.shared.changeSummary.goneForGood")}</Heading>
          <div>
            {goneForGood.text} {goneForGood.action}
          </div>
        </section>
      )}
      {stays && (
        <section className={cx(styles.row, styles.muted)}>
          <Heading>{t("ui.shared.changeSummary.stays")}</Heading>
          <span>{stays}</span>
        </section>
      )}
    </div>
  );
}
