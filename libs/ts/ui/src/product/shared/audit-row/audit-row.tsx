import { ChevronRight, Landmark, User } from "lucide-react";
import type { ReactNode } from "react";
import { Icon } from "../../../icon";
import { Avatar, AvatarFallback } from "../../../primitives/avatar";
import { Button } from "../../../primitives/button";
import { Tile } from "../../../primitives/tile";
import { HarnessLogo } from "../../agents/harness-logo";
import styles from "./audit-row.module.css";

export type AuditIdentity = {
  name: string;
  initials: string;
  agent?: boolean;
  /** A removed person, shown on a pale avatar. */
  former?: boolean;
  harness?: string;
  actorNote?: string;
  system?: boolean;
};

function ActorMark({
  actor,
  size,
}: {
  actor: AuditIdentity;
  size: "sm" | "md";
}) {
  if (actor.system) return <Icon icon={Landmark} size="md" />;
  if (actor.agent || actor.harness)
    return <Tile size={size} letter={actor.initials} />;
  return (
    <Avatar
      aria-hidden="true"
      size={size}
      variant={actor.former ? "pale" : "default"}
    >
      <AvatarFallback>{actor.initials || <Icon icon={User} />}</AvatarFallback>
    </Avatar>
  );
}

function ActorName({
  actor,
  nested,
}: {
  actor: AuditIdentity;
  nested?: boolean;
}) {
  return (
    <strong className={styles.actorName}>
      {actor.name}
      {actor.harness && (
        <>
          {" "}
          <HarnessLogo
            harness={actor.harness}
            namedBy={actor.name}
            presentation={nested ? "nested" : "icon"}
          />
        </>
      )}
      {actor.actorNote}
    </strong>
  );
}

export function AuditActor({
  actor,
  children,
}: {
  actor: AuditIdentity;
  /** Words that follow the name and wrap under it. */
  children?: ReactNode;
}) {
  return (
    <span className={styles.actor}>
      <span className={styles.actorMark}>
        <ActorMark actor={actor} size="sm" />
      </span>
      <span className={styles.actorWords}>
        {/* The sentence is English regardless of the script its names use. */}
        <bdi dir="ltr">
          <ActorName actor={actor} />
          {children}
        </bdi>
      </span>
    </span>
  );
}

export function AuditRow({
  actor,
  description,
  date,
  selected,
  onOpen,
}: {
  actor: AuditIdentity;
  description: string;
  date: string;
  selected?: boolean;
  onOpen: () => void;
}) {
  return (
    <Button
      className={styles.row}
      size="lg"
      variant="ghost"
      aria-expanded={selected}
      onClick={onOpen}
    >
      <span className={styles.layout}>
        <span className={styles.mark}>
          <ActorMark actor={actor} size="md" />
        </span>
        <span className={styles.words}>
          <ActorName actor={actor} nested />
          <span className={styles.description}>{description}</span>
        </span>
        <span className={styles.date}>{date}</span>
        <Icon className={styles.chevron} icon={ChevronRight} />
      </span>
    </Button>
  );
}
