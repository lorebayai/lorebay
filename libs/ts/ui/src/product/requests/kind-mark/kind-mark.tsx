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
  type?: "person" | "agent" | "org";
  tint?: 1 | 2 | 3;
};

export type KindMarkProps = Omit<PartProps<"span">, "children"> & {
  actor: KindActor;
  kind: ActivityKind;
};

export function KindMark({
  actor,
  kind,
  className,
  render,
  ...props
}: KindMarkProps) {
  const { name, type, tint } = actor;
  const letter = Array.from(name)[0] ?? "";
  return renderElement(
    "span",
    mergeProps(
      {
        className: partClassName(css.activityMark, className),
        "aria-hidden": true,
        children: (
          <>
            {type === "org" ? (
              <Mark className={css.actorTile} />
            ) : type === "agent" ? (
              <Tile
                size="sm"
                className={css.actorTile}
                letter={letter}
                tone={tones[tint ?? 1]}
              />
            ) : (
              <Avatar size="sm" className={css.actorTile}>
                <AvatarFallback>{letter}</AvatarFallback>
              </Avatar>
            )}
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
