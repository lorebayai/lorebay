"use client";

import { useTranslations } from "#translator";
import { ChevronRight } from "lucide-react";
import { useRef, useState } from "react";
import { Icon } from "../../icon";
import { cx } from "../../styles/cx";
import {
  Popover,
  type PopoverProps,
  PopoverContent,
  PopoverTitle,
  PopoverTrigger,
} from "../popover";
import { useOpensAsSheet } from "../popover/use-opens-as-sheet";
import {
  Avatar,
  AvatarFallback,
  AvatarImage,
  type AvatarProps,
} from "./avatar";
import styles from "./avatar.module.css";

export interface AvatarStackPerson {
  id: string;
  name: string;
  initials: string;
  src?: string;
  variant?: AvatarProps["variant"];
  detail?: string;
}

export interface AvatarStackProps {
  people: readonly AvatarStackPerson[];
  label: string;
  summary?: string;
  className?: string;
  presentation?: PopoverProps["presentation"];
  defaultOpen?: boolean;
}

function Face({
  person,
  size,
}: {
  person: AvatarStackPerson;
  size: AvatarProps["size"];
}) {
  return (
    <Avatar aria-hidden="true" size={size} variant={person.variant}>
      {person.src && <AvatarImage src={person.src} alt="" />}
      <AvatarFallback
        className={styles.stackInitials}
        data-initials={person.initials}
      />
    </Avatar>
  );
}

export function AvatarStack(props: AvatarStackProps) {
  if (props.people.length === 0) return null;
  return <AvatarStackContent {...props} />;
}

function AvatarStackContent({
  people,
  label,
  summary,
  className,
  presentation = "auto",
  defaultOpen = false,
}: AvatarStackProps) {
  const t = useTranslations();
  const [open, setOpen] = useState(defaultOpen);
  const opensAsSheet = useOpensAsSheet(presentation);
  const [instant, setInstant] = useState(true);
  const trigger = useRef<HTMLButtonElement>(null);
  const panel = useRef<HTMLDivElement>(null);
  const restoringFocus = useRef(false);
  const visibleFaces = people.length <= 5 ? people : people.slice(0, 4);
  const remaining = people.length - visibleFaces.length;
  const triggerLabel =
    summary && !label.includes(summary)
      ? t("ui.primitives.avatarStack.summaryLabel", { summary, label })
      : label;

  return (
    <Popover
      open={open}
      onOpenChange={(next, details) => {
        setInstant(details.source === "keyboard");
        setOpen(next);
      }}
      presentation={presentation}
      openOnHover={!opensAsSheet}
      delay={300}
      closeDelay={150}
    >
      <PopoverTrigger
        ref={trigger}
        className={cx(styles.stackTrigger, className)}
        data-summary={summary ? "" : undefined}
        aria-label={triggerLabel}
        onFocus={(event) => {
          if (
            !opensAsSheet &&
            !restoringFocus.current &&
            !panel.current?.contains(event.relatedTarget) &&
            event.currentTarget.matches(":focus-visible")
          ) {
            setInstant(true);
            setOpen(true);
          }
        }}
      >
        <span className={styles.stackFaces} aria-hidden="true">
          {visibleFaces.map((person) => (
            <Face key={person.id} person={person} size="sm" />
          ))}
          {remaining > 0 && (
            <span className={styles.stackMore} data-count={remaining} />
          )}
        </span>
        {summary && (
          <>
            <span className={styles.stackSummary}>{summary}</span>
            <Icon icon={ChevronRight} className={styles.stackChevron} />
          </>
        )}
      </PopoverTrigger>
      <PopoverContent
        ref={panel}
        className={styles.stackPanel}
        data-instant={instant ? "" : undefined}
        align="end"
        sideOffset={6}
        initialFocus={opensAsSheet ? "content" : "none"}
        finalFocus={() => {
          restoringFocus.current = true;
          queueMicrotask(() => {
            restoringFocus.current = false;
          });
          return trigger.current;
        }}
      >
        {({ presentation: layout }) => (
          <>
            <PopoverTitle className={styles.stackTitle}>{label}</PopoverTitle>
            <ul
              className={styles.stackPeople}
              tabIndex={0}
              aria-label={t("ui.primitives.avatarStack.people")}
            >
              {people.map((person) => (
                <li key={person.id}>
                  <Face
                    person={person}
                    size={layout === "sheet" ? "md" : "xs"}
                  />
                  <span className={styles.stackName}>{person.name}</span>
                  {person.detail && (
                    <small className={styles.stackDetail}>
                      {person.detail}
                    </small>
                  )}
                </li>
              ))}
            </ul>
          </>
        )}
      </PopoverContent>
    </Popover>
  );
}
