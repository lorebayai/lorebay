import { useTranslations } from "#translator";
import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import { FileText } from "lucide-react";
import type { ReactNode } from "react";
import { Icon } from "../../../icon";
import {
  Avatar,
  AvatarFallback,
  AvatarImage,
} from "../../../primitives/avatar";
import { Tile } from "../../../primitives/tile";
import { VisuallyHidden } from "../../../primitives/visually-hidden";
import { partClassName } from "../../../styles/part-class-name";
import type { ActorIdentity } from "../../shared/actor-mark";
import { personInitials } from "../../shared/person-initials";
import styles from "./entry-row.module.css";

export type EntryRowListProps = PartProps<"ul">;

export function EntryRowList({
  className,
  render,
  ...props
}: EntryRowListProps) {
  return renderElement(
    "ul",
    mergeProps(
      { className: partClassName(styles.list, className), role: "list" },
      props,
    ),
    render,
  );
}

type EntryRowActor = ActorIdentity & { harness?: string };

type EntryRowLink = Omit<PartProps<"a">, "children"> & {
  href: string;
  name: string;
};

export type EntryRowProps = EntryRowLink & {
  variant?: "folder" | "compact";
  summary?: string;
  actor?: EntryRowActor;
  updated?: string;
  dateTime?: string;
};

function EntryActor({ actor }: { actor: EntryRowActor }) {
  const t = useTranslations();
  const initial = Array.from(actor.name.trim())[0] ?? "";
  const bdi = (value: ReactNode) => <bdi>{value}</bdi>;

  return actor.kind === "agent" ? (
    <>
      <Tile letter={actor.letter ?? initial} size="xs" tone={actor.tone} />
      <VisuallyHidden>
        {actor.harness
          ? t.rich("ui.knowledge.entryRow.writtenByWithHarness", {
              name: actor.name,
              harness: actor.harness,
              v: bdi,
            })
          : t.rich("ui.knowledge.entryRow.writtenBy", {
              name: actor.name,
              v: bdi,
            })}
      </VisuallyHidden>
    </>
  ) : (
    <>
      <Avatar aria-hidden="true" size="xs">
        {actor.src && <AvatarImage src={actor.src} alt="" />}
        <AvatarFallback>
          {actor.initials ?? personInitials(actor.name)}
        </AvatarFallback>
      </Avatar>
      <VisuallyHidden>
        {t.rich("ui.knowledge.entryRow.approvedBy", {
          name: actor.name,
          v: bdi,
        })}
      </VisuallyHidden>
    </>
  );
}

function RowLink({
  className,
  render,
  variant,
  ...props
}: PartProps<"a"> & { variant: "folder" | "compact" }) {
  return (
    <li className={styles.item}>
      {renderElement(
        "a",
        mergeProps(
          {
            className: partClassName(styles.row, className),
            "data-variant": variant,
          },
          props,
        ),
        render,
      )}
    </li>
  );
}

export function EntryRow(props: EntryRowProps) {
  const {
    name,
    variant = "folder",
    updated,
    dateTime,
    actor,
    summary,
    ...link
  } = props;

  return (
    <RowLink {...link} variant={variant}>
      <Icon icon={FileText} className={styles.leading} />
      <span className={styles.name} title={name}>
        {name}
      </span>
      {summary && <span className={styles.summary}>{summary}</span>}
      {(updated || actor) && (
        <span className={styles.when}>
          {updated &&
            (dateTime ? <time dateTime={dateTime}>{updated}</time> : updated)}
          {actor && <EntryActor actor={actor} />}
        </span>
      )}
    </RowLink>
  );
}
