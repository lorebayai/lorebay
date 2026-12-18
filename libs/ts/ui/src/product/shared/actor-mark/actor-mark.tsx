import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import {
  Avatar,
  AvatarFallback,
  AvatarImage,
} from "../../../primitives/avatar";
import { Tag } from "../../../primitives/tag";
import { Tile, type TileProps } from "../../../primitives/tile";
import { VisuallyHidden } from "../../../primitives/visually-hidden";
import { partClassName } from "../../../styles/part-class-name";
import { AgentMark } from "../agent-mark";
import { personInitials } from "../person-initials";
import styles from "./actor-mark.module.css";

type Tone = Exclude<TileProps["tone"], "inverse">;
type SpanProps = Omit<PartProps<"span">, "children">;

type PersonActor = {
  kind: "person";
  name: string;
  initials?: string;
  src?: string;
  state?: "invited" | "removed";
};

type AgentActor = {
  kind: "agent";
  name: string;
  letter?: string;
  tone?: Tone;
};

export type ActorIdentity = PersonActor | AgentActor;

export type ActorMarkProps = SpanProps & {
  actor: ActorIdentity;
  viewer?: boolean;
};

function initial(name: string) {
  return Array.from(name.trim())[0] ?? "";
}

function PersonFace({
  actor,
  size,
}: {
  actor: PersonActor;
  size: "sm" | "md";
}) {
  const variant = { invited: "hollow", removed: "pale" } as const;

  return (
    <Avatar
      aria-hidden="true"
      size={size}
      variant={actor.state && variant[actor.state]}
      className={styles.face}
    >
      {actor.src && !actor.state && <AvatarImage src={actor.src} alt="" />}
      <AvatarFallback>
        {actor.initials ?? personInitials(actor.name)}
      </AvatarFallback>
    </Avatar>
  );
}

const memberLabels = { invited: "Invited", removed: "Removed" } as const;

export function ActorMark({
  actor,
  viewer,
  className,
  render,
  ...props
}: ActorMarkProps) {
  const state = actor.kind === "person" ? actor.state : undefined;
  const label = state ? memberLabels[state] : viewer ? "You" : undefined;

  return renderElement(
    "span",
    mergeProps(
      {
        className: partClassName(styles.mark, className),
        "data-state": state,
        children: (
          <>
            {actor.kind === "agent" ? (
              <AgentMark
                name={actor.name}
                letter={actor.letter}
                tone={actor.tone}
              />
            ) : (
              <span className={styles.person}>
                <PersonFace actor={actor} size="sm" />
                <span className={styles.name}>{actor.name}</span>
              </span>
            )}
            {label && <Tag>{label}</Tag>}
          </>
        ),
      },
      props,
    ),
    render,
  );
}

export type ActorMentionProps = SpanProps & {
  name: string;
} & (
    | { variant: "agent"; tone?: Tone }
    | { variant?: "person" | "removed"; tone?: never }
  );

export function ActorMention({
  name,
  variant = "person",
  tone = "tint-1",
  className,
  render,
  ...props
}: ActorMentionProps) {
  return renderElement(
    "span",
    mergeProps(
      {
        className: partClassName(styles.mention, className),
        "data-variant": variant,
        "data-tone": variant === "agent" ? tone : undefined,
        children: (
          <>
            @{name}
            {variant === "removed" && (
              <VisuallyHidden> (removed)</VisuallyHidden>
            )}
          </>
        ),
      },
      props,
    ),
    render,
  );
}

export type ActorStackProps = SpanProps & {
  actors: readonly (ActorIdentity & { id: string })[];
  /** Number of additional actors omitted from the stack. */
  extraCount?: number;
  summary?: string;
};

export function ActorStack({
  actors,
  extraCount = 0,
  summary,
  className,
  render,
  ...props
}: ActorStackProps) {
  const hasExtra = extraCount > 0;
  if (!actors.length && !hasExtra) return null;

  const names = actors.map(({ name }) => name).join(", ");
  const extra = `${String(extraCount)} more`;
  const label = hasExtra ? [names, extra].filter(Boolean).join(" and ") : names;

  return renderElement(
    "span",
    mergeProps(
      {
        className: partClassName(styles.stackLine, className),
        children: (
          <>
            <span className={styles.stack} role="img" aria-label={label}>
              {actors.map((actor) =>
                actor.kind === "agent" ? (
                  <Tile
                    key={actor.id}
                    letter={actor.letter ?? initial(actor.name)}
                    tone={actor.tone}
                  />
                ) : (
                  <PersonFace key={actor.id} actor={actor} size="md" />
                ),
              )}
              {hasExtra && (
                <span className={styles.more} aria-hidden="true">
                  {extraCount >= 99 ? "99+" : extraCount}
                </span>
              )}
            </span>
            {summary}
          </>
        ),
      },
      props,
    ),
    render,
  );
}
