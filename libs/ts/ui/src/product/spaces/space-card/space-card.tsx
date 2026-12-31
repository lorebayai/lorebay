"use client";

import { useTranslations } from "#translator";
import {
  Archive,
  Check,
  ChevronRight,
  LockKeyhole,
  type LucideIcon,
} from "lucide-react";
import { useRef, useState, type MouseEventHandler } from "react";
import { Icon } from "../../../icon";
import { ConfirmDialog } from "../../../patterns/confirm-dialog";
import {
  Avatar,
  AvatarFallback,
  AvatarImage,
} from "../../../primitives/avatar";
import { Badge } from "../../../primitives/badge";
import { Button } from "../../../primitives/button";
import { Card } from "../../../primitives/card";
import { personInitials } from "../../shared/person-initials";
import { Link } from "../../../primitives/link";
import { Tag } from "../../../primitives/tag";
import { Tile, type TileProps } from "../../../primitives/tile";
import { VisuallyHidden } from "../../../primitives/visually-hidden";
import { cx } from "../../../styles/cx";
import type { AgentMarkProps } from "../../shared/agent-mark";
import { StatusLabel } from "../../shared/status-label";
import { SpaceGoals, type SpaceGoal } from "./space-goals";
import styles from "./space-card.module.css";

export interface SpacePerson {
  id: string;
  name: string;
  src?: string;
}

export type SpaceAgent = Pick<AgentMarkProps, "name" | "letter" | "tone"> & {
  id: string;
};

type OpenSpace = {
  href: string;
  onOpen?: MouseEventHandler<HTMLAnchorElement>;
};

export type SpaceAccess =
  | (OpenSpace & {
      kind: "member";
      role: string;
      goals: readonly SpaceGoal[];
      knowledge?: string;
      people: number;
      agents: number;
      faces?: readonly SpacePerson[];
      marks?: readonly SpaceAgent[];
      request?: { agent: SpaceAgent; age: string; waitingOn: string };
    })
  | (OpenSpace & {
      kind: "open";
      description: string;
      people: number;
      agents: number;
      onJoin?: () => void | Promise<void>;
    })
  | (OpenSpace & {
      kind: "private";
      orgName: string;
      onJoin?: () => void | Promise<void>;
    })
  | (OpenSpace & { kind: "archived"; archived: string });

export interface SpaceCardProps {
  name: string;
  icon: LucideIcon;
  tone?: TileProps["tone"];
  access: SpaceAccess;
  lead?: boolean;
  changed?: boolean;
  waiting?: number;
  variant?: "card" | "phone";
  className?: string;
}

function SpaceTitle({
  name,
  access,
  lead,
  changed,
  waiting,
  linked = false,
}: Pick<SpaceCardProps, "name" | "access" | "lead" | "changed" | "waiting"> & {
  linked?: boolean;
}) {
  const t = useTranslations();
  return (
    <>
      {linked ? (
        <a
          className={cx(styles.name, styles.open)}
          href={access.href}
          onClick={access.onOpen}
        >
          {name}
        </a>
      ) : (
        <span className={styles.name}>{name}</span>
      )}
      {lead && (
        <Tag className={styles.flag}>{t("ui.spaces.spaceCard.lead")}</Tag>
      )}
      {changed && (
        <Badge
          variant="dot"
          className={styles.changed}
          role="img"
          aria-hidden={false}
          aria-label={t("ui.spaces.spaceCard.changed")}
        />
      )}
      {Boolean(waiting) && (
        <Badge
          className={styles.waiting}
          count={waiting}
          role="img"
          aria-label={t("ui.spaces.spaceCard.waitingLabel", {
            count: waiting ?? 0,
          })}
        />
      )}
    </>
  );
}

function SpacePeople({
  access,
}: {
  access: Extract<SpaceAccess, { kind: "member" }>;
}) {
  const t = useTranslations();
  return (
    <span className={styles.people}>
      <span className={styles.peopleGroup}>
        {Boolean(access.faces?.length) && (
          <span className={styles.stack} aria-hidden="true">
            {access.faces?.map((person) => (
              <Avatar key={person.id} size="xs">
                {person.src && <AvatarImage src={person.src} alt="" />}
                <AvatarFallback>{personInitials(person.name)}</AvatarFallback>
              </Avatar>
            ))}
          </span>
        )}
        {t("ui.spaces.spaceCard.personCount", { count: access.people })}
      </span>
      {access.agents > 0 && (
        <span className={styles.peopleGroup}>
          {Boolean(access.marks?.length) && (
            <span className={styles.stack} aria-hidden="true">
              {access.marks?.map(({ id, name, letter, tone }) => (
                <Tile
                  key={id}
                  size="xs"
                  tone={tone}
                  letter={letter ?? personInitials(name, 1)}
                />
              ))}
            </span>
          )}
          {t("ui.spaces.spaceCard.agentCount", { count: access.agents })}
        </span>
      )}
    </span>
  );
}

function SpaceDescription({
  access,
}: {
  access: Exclude<SpaceAccess, { kind: "member" }>;
}) {
  const t = useTranslations();
  return (
    <span className={styles.description}>
      {access.kind === "private" && (
        <>
          <Icon icon={LockKeyhole} />{" "}
          <span>{t("ui.spaces.spaceCard.private")}</span>
        </>
      )}
      {access.kind === "archived" && (
        <>
          <Icon icon={Archive} />{" "}
          <span>
            {t("ui.spaces.spaceCard.archived", { date: access.archived })}
          </span>
        </>
      )}
      {access.kind === "open" && <span>{access.description}</span>}
    </span>
  );
}

function SpaceAction({
  access,
  name,
  small,
}: {
  access: Exclude<SpaceAccess, { kind: "member" }>;
  name: string;
  small: boolean;
}) {
  const t = useTranslations();
  const [joined, setJoined] = useState(false);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState(false);
  const ownerJoined = useRef(false);
  const returnFocus = useRef(false);
  const size = small ? "sm" : "md";
  const wrappedName = `\u2068${name}\u2069`;
  const joinedLabel =
    access.kind === "private"
      ? t("ui.spaces.spaceCard.joinedAsOwner")
      : t("ui.spaces.spaceCard.joined");

  async function join(button: HTMLElement) {
    if (access.kind !== "open" || !access.onJoin || loading) return;

    setError(false);
    setLoading(true);
    try {
      await access.onJoin();
      returnFocus.current = button.ownerDocument.activeElement === button;
      setJoined(true);
    } catch {
      setError(true);
    } finally {
      setLoading(false);
    }
  }

  return (
    <span className={styles.action}>
      <VisuallyHidden role="status">
        {joined
          ? access.kind === "private"
            ? t("ui.spaces.spaceCard.joinedAsOwnerStatus", {
                name: wrappedName,
              })
            : t("ui.spaces.spaceCard.joinedStatus", { name: wrappedName })
          : ""}
      </VisuallyHidden>
      {joined ? (
        <span className={styles.joined}>
          <Icon icon={Check} /> {joinedLabel} ·
          <Link
            href={access.href}
            onClick={access.onOpen}
            aria-label={t("ui.spaces.spaceCard.openLabel", {
              name: wrappedName,
            })}
            ref={(link) => {
              if (link && returnFocus.current) {
                returnFocus.current = false;
                link.focus({ preventScroll: true });
              }
            }}
          >
            {t("ui.spaces.spaceCard.open")} <Icon icon={ChevronRight} />
          </Link>
        </span>
      ) : access.kind === "private" ? (
        <ConfirmDialog
          presentation="dialog"
          title={t.rich("ui.spaces.spaceCard.joinAsOwnerTitle", {
            name,
            bdi: (chunks) => <bdi>{chunks}</bdi>,
          })}
          description={t.rich("ui.spaces.spaceCard.joinAsOwnerDescription", {
            org: access.orgName,
            bdi: (chunks) => <bdi>{chunks}</bdi>,
          })}
          trigger={
            <Button size={size} disabled={!access.onJoin}>
              {t("ui.spaces.spaceCard.joinAsOwnerTrigger")}
            </Button>
          }
          cancelLabel={t("ui.spaces.spaceCard.cancel")}
          confirmLabel={t("ui.spaces.spaceCard.joinAsOwnerConfirm")}
          onConfirm={async () => {
            setError(false);
            try {
              await access.onJoin?.();
              ownerJoined.current = true;
            } catch (cause) {
              setError(true);
              throw cause;
            }
          }}
          onOpenChange={(open) => {
            if (open) setError(false);
          }}
          onOpenChangeComplete={(open) => {
            if (!open && ownerJoined.current) {
              returnFocus.current = true;
              setJoined(true);
            }
          }}
        >
          {error && (
            <span role="alert" className={styles.meta}>
              {t("ui.spaces.spaceCard.joinFailed")}
            </span>
          )}
        </ConfirmDialog>
      ) : access.kind === "archived" ? (
        <Button
          size={size}
          render={<a href={access.href} onClick={access.onOpen} />}
        >
          {t("ui.spaces.spaceCard.open")}
        </Button>
      ) : (
        <Button
          size={size}
          loading={loading}
          disabled={!access.onJoin}
          onClick={(event) => void join(event.currentTarget)}
        >
          {t("ui.spaces.spaceCard.join")}
        </Button>
      )}
      {error && access.kind === "open" && (
        <span role="alert" className={styles.meta}>
          {t("ui.spaces.spaceCard.joinFailed")}
        </span>
      )}
    </span>
  );
}

export function SpaceCard({
  variant = "card",
  className,
  ...props
}: SpaceCardProps) {
  const t = useTranslations();
  const { name, icon, tone, access } = props;
  const member = access.kind === "member";
  const tile = (
    <Tile
      className={styles.spaceTile}
      icon={icon}
      tone={tone}
      size={variant === "phone" ? "phone" : "md"}
    />
  );
  const title = <SpaceTitle {...props} linked={member} />;
  const detail = member ? (
    <SpaceGoals goals={access.goals} fallback={access.knowledge} />
  ) : (
    <SpaceDescription access={access} />
  );
  const action = member ? null : (
    <SpaceAction access={access} name={name} small={variant === "phone"} />
  );

  return (
    <Card
      className={cx(styles.card, className)}
      data-variant={variant}
      data-member={member ? "" : undefined}
    >
      {variant === "phone" ? (
        <>
          {tile}
          <span className={styles.details}>
            <span className={styles.top}>{title}</span>
            {detail}
            {action}
          </span>
        </>
      ) : (
        <>
          <span className={styles.top}>
            {tile}
            {title}
          </span>
          {detail}
          {member && <SpacePeople access={access} />}
          {member && access.request && (
            <span className={styles.request}>
              <Tile
                size="xs"
                tone={access.request.agent.tone}
                letter={
                  access.request.agent.letter ??
                  personInitials(access.request.agent.name, 1) ??
                  ""
                }
              />
              <span>
                {t.rich("ui.spaces.spaceCard.askedToJoin", {
                  agent: access.request.agent.name,
                  age: access.request.age,
                  bdi: (chunks) => <bdi>{chunks}</bdi>,
                })}
              </span>
              <StatusLabel
                object="request"
                state="waiting"
                who={access.request.waitingOn}
              />
            </span>
          )}
          {access.kind === "open" && (
            <span className={styles.meta}>
              {t("ui.spaces.spaceCard.personCount", { count: access.people })} ·{" "}
              {t("ui.spaces.spaceCard.agentCount", { count: access.agents })}
            </span>
          )}
          {action}
        </>
      )}
    </Card>
  );
}
