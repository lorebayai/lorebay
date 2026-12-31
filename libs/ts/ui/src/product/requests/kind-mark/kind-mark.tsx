import { personInitials } from "../../shared/person-initials";
import { Avatar, AvatarFallback } from "../../../primitives/avatar";
import { Icon } from "../../../icon";
import { Mark } from "../../../brand/mark";
import { Tile } from "../../../primitives/tile";
import {
  BookOpen,
  Building2,
  CircleCheck,
  CircleHelp,
  Eye,
  Layers,
  ListChecks,
  MessageSquare,
  Shield,
  Stamp,
  Target,
} from "lucide-react";
import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import { partClassName } from "../../../styles/part-class-name";
import css from "./kind-mark.module.css";

export const kindIcons = {
  Question: CircleHelp,
  Approval: Stamp,
  Review: Eye,
  Result: CircleCheck,
  Task: ListChecks,
  Goal: Target,
  "Goal decision": Target,
  Space: Layers,
  Org: Building2,
  Knowledge: BookOpen,
  Comment: MessageSquare,
  Reply: MessageSquare,
  Security: Shield,
};

const tones = { 1: "tint-1", 2: "tint-2", 3: "tint-3" } as const;

export type ActivityKind = keyof typeof kindIcons;

const verbs: Partial<Record<ActivityKind, string>> = {
  Question: "answer",
  Approval: "approve",
  Review: "review",
  "Goal decision": "decide",
};

export type KindActor = {
  name: string;
  /** The tile's letter, where the name doesn't start with it. */
  initial?: string;
  type?: "person" | "agent" | "org";
  tint?: 1 | 2 | 3;
  logo?: string;
  harness?: string;
};

export type KindMarkProps = Omit<PartProps<"span">, "children"> & {
  actor: KindActor;
  kind: ActivityKind;
};

function ActorTile({ actor }: { actor: KindActor }) {
  const { name, initial, type, tint, logo } = actor;
  const trimmed = name.trim();
  const letter = initial ?? personInitials(trimmed, 1);
  if (type === "org") {
    if (logo) {
      return (
        <Tile
          size="sm"
          tone="inverse"
          variant="label"
          className={css.actorTile}
          image={{ src: logo, fallbackLetter: letter }}
        />
      );
    }
    if (trimmed !== "Lorebay" && letter) {
      return (
        <Tile
          size="sm"
          tone="inverse"
          variant="label"
          className={css.actorTile}
          letter={letter}
        />
      );
    }
    return <Mark className={css.actorTile} />;
  }
  if (type === "agent") {
    return (
      <Tile
        size="sm"
        className={css.actorTile}
        letter={letter}
        tone={tones[tint ?? 1]}
      />
    );
  }
  return (
    <Avatar size="sm" className={css.actorTile}>
      <AvatarFallback>{letter}</AvatarFallback>
    </Avatar>
  );
}

export function KindMark({
  actor,
  kind,
  className,
  render,
  ...props
}: KindMarkProps) {
  return renderElement(
    "span",
    mergeProps(
      {
        className: partClassName(css.activityMark, className),
        "aria-hidden": true,
        children: (
          <>
            <ActorTile actor={actor} />
            <span className={css.activityBadge} data-verb={verbs[kind]}>
              <Icon icon={kindIcons[kind]} className={css.badgeIcon} />
            </span>
          </>
        ),
      },
      props,
    ),
    render,
  );
}
