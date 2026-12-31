"use client";

import { useTranslations } from "#translator";
import { KeyRound, Lock, UserRound, type LucideIcon } from "lucide-react";
import { useState, type ReactNode } from "react";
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
import {
  changeWorkLines,
  sumChangeWork,
  type ChangeSummaryRecipient,
  type ChangeWork,
} from "./change-summary-data";
import styles from "./change-summary.module.css";

type ChangeSummaryHandoffRow = {
  id: string;
  icon: LucideIcon;
  label: ReactNode;
  control: ReactNode;
};

export type ChangeSummaryAgent = Pick<
  AgentMarkProps,
  "name" | "harness" | "tone"
> &
  ChangeWork & { id: string };

export type ChangeSummaryProps = {
  passesOn?: {
    recipients?: readonly ChangeSummaryRecipient[];
    handoffs?: readonly ChangeSummaryHandoffRow[];
    otherOwner?: string;
  };
  stops?: {
    agents?: readonly ChangeSummaryAgent[];
    otherWork?: ChangeWork;
    summaryCounts?: readonly string[];
    accessLine?: string;
  };
  goneForGood?: { text: ReactNode; action?: ReactNode };
  stays?: string;
  headingLevel?: "h2" | "h3";
  layout?: "dialog" | "page";
  phone?: boolean;
  className?: string;
};

const recipientLimit = 3;
const agentLimit = 4;
const focusRevealed = (item: HTMLElement | null) => {
  item?.focus();
};
const itemOrder = { space: 0, private_spaces: 0, goal: 1, requests: 2 };

function ExpandableItems<T>({
  items,
  limit,
  pinned,
  renderItem,
}: {
  items: readonly T[];
  limit: number;
  pinned?: (item: T) => boolean | undefined;
  renderItem: (item: T, focus: boolean) => ReactNode;
}) {
  const t = useTranslations();
  const [expanded, setExpanded] = useState(false);
  const end = Math.max(limit, items.filter((item) => pinned?.(item)).length);
  return (
    <>
      {(expanded ? items : items.slice(0, end)).map((item, index) =>
        renderItem(item, expanded && index === end),
      )}
      {!expanded && items.length > end && (
        <Button
          className={styles.more}
          variant="ghost"
          size="sm"
          onClick={() => {
            setExpanded(true);
          }}
        >
          {t("ui.shared.changeSummary.more", { count: items.length - end })}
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
  return (
    <div className={cx(styles.row, styles.recipient)}>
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
        <bdi>
          {person.isYou ? t("ui.shared.changeSummary.you") : person.name}
        </bdi>
        {!person.isYou && sameName.length > 0 && context && (
          <bdi className={styles.muted}>({context})</bdi>
        )}
      </div>
      <div className={styles.items}>
        <ExpandableItems
          items={ordered}
          limit={recipientLimit}
          pinned={(item) => item.gainsAccess}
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
                  className={item.gainsAccess ? styles.warning : undefined}
                />
              )}
              <bdi>{item.label}</bdi>
              {item.gainsAccess && item.kind === "space" && (
                <span className={styles.warning}>
                  {t("ui.shared.changeSummary.canRead")}
                </span>
              )}
              {item.spaceName && (
                <bdi className={styles.muted}>{item.spaceName}</bdi>
              )}
            </div>
          )}
        />
      </div>
    </div>
  );
}

export function ChangeSummary({
  passesOn,
  stops,
  goneForGood,
  stays,
  phone,
  layout = "dialog",
  headingLevel: Heading = layout === "page" ? "h2" : "h3",
  className,
}: ChangeSummaryProps) {
  const t = useTranslations();
  const hasNewAccess = ({ items }: ChangeSummaryRecipient) =>
    items.some((item) => item.kind === "space" && item.gainsAccess);
  const recipients = (passesOn?.recipients ?? []).toSorted(
    (a, b) => Number(hasNewAccess(b)) - Number(hasNewAccess(a)),
  );
  const agents = stops?.agents ?? [];
  const [single] = agents;
  const otherWork = stops?.otherWork ?? {};
  const counts = [
    ...changeWorkLines(
      t,
      agents.length > 1 ? sumChangeWork([...agents, otherWork]) : otherWork,
    ),
    ...(stops?.summaryCounts ?? []),
  ];
  const mark = ({ name, harness, tone }: ChangeSummaryAgent) => (
    <AgentMark
      name={name}
      harness={harness || undefined}
      tone={tone}
      badge="corner"
    />
  );
  return (
    <div
      className={cx(styles.summary, className)}
      data-phone={phone || undefined}
    >
      {(recipients.length > 0 ||
        (passesOn?.handoffs?.length ?? 0) > 0 ||
        passesOn?.otherOwner) && (
        <section>
          <Heading>{t("ui.shared.changeSummary.passesOn")}</Heading>
          {recipients.map((recipient) => (
            <Recipient
              key={recipient.person.id}
              recipient={recipient}
              recipients={recipients}
            />
          ))}
          {passesOn?.handoffs?.map(({ id, icon, label, control }) => (
            <div className={cx(styles.row, styles.handoff)} key={id}>
              <span className={styles.identity}>
                <Icon icon={icon} />
                {label}
              </span>
              <div>{control}</div>
            </div>
          ))}
          {passesOn?.otherOwner && (
            <div className={cx(styles.row, styles.muted)}>
              <span className={styles.identity}>
                <Icon icon={Lock} />
                {t("ui.shared.changeSummary.otherOwner")}
              </span>
              <span>{passesOn.otherOwner}</span>
            </div>
          )}
        </section>
      )}
      {(agents.length > 0 || counts.length > 0 || stops?.accessLine) && (
        <section>
          <Heading>{t("ui.shared.changeSummary.stops")}</Heading>
          {agents.length === 1 && single ? (
            <div className={styles.row}>
              {mark(single)}
              <div className={styles.items}>
                {changeWorkLines(t, single).map((line) => (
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
          <div className={styles.counts}>
            {counts.map((line) => (
              <span key={line}>{line}</span>
            ))}
          </div>
          {stops?.accessLine && (
            <div className={cx(styles.row, styles.muted)}>
              <span className={styles.identity} hidden={phone || undefined}>
                <Icon icon={KeyRound} />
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
