"use client";

import { useTranslations } from "#translator";
import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import { ChevronRight } from "lucide-react";
import { Icon } from "../../../icon";
import { Link, type LinkProps } from "../../../primitives/link";
import {
  Tooltip,
  TooltipContent,
  TooltipTrigger,
} from "../../../primitives/tooltip";
import { cx } from "../../../styles/cx";
import { partClassName } from "../../../styles/part-class-name";
import styles from "./object-ref.module.css";

type ObjectRefContext =
  | { variant?: "title" | "key"; space?: never }
  | { variant: "space"; space: string };

type AvailableObjectRef = Omit<
  LinkProps,
  "children" | "href" | "title" | "variant"
> & {
  state?: "available";
  href: string;
  title: string;
  objectKey?: string;
};

type UnavailableObjectRef = {
  state: "unavailable";
  objectKey: string;
  className?: string;
};

type DeletedObjectRef = {
  state: "deleted";
  title: string;
  objectKey?: string;
  className?: string;
};

export type ObjectRefProps = ObjectRefContext &
  (AvailableObjectRef | UnavailableObjectRef | DeletedObjectRef);

function AvailableRef({
  state = "available",
  variant = "title",
  space,
  title,
  objectKey,
  className,
  "aria-label": ariaLabel,
  ...props
}: AvailableObjectRef & ObjectRefContext) {
  const visibleKey = variant !== "title" && objectKey;
  const label =
    ariaLabel ??
    (objectKey || space
      ? [space, objectKey, title].filter(Boolean).join(" ")
      : undefined);
  const linkProps = {
    ...props,
    className: partClassName(styles.link, className),
    "data-variant": variant,
    "data-state": state,
    "aria-label": label,
  };
  const content = (
    <>
      {visibleKey && <span className={styles.key}>{objectKey} </span>}
      <span>{title}</span>
    </>
  );

  if (variant === "title" && objectKey) {
    return (
      <Tooltip
        delay={0}
        onOpenChange={(open, details) => {
          if (
            open &&
            details.reason === "trigger-hover" &&
            !window.matchMedia("(hover: hover) and (pointer: fine)").matches
          ) {
            details.cancel();
          }
        }}
      >
        <TooltipTrigger
          render={(triggerProps) => {
            // The key already belongs to the link's accessible name.
            return (
              <Link
                {...mergeProps(triggerProps, linkProps)}
                aria-describedby={linkProps["aria-describedby"]}
              />
            );
          }}
        >
          {content}
        </TooltipTrigger>
        <TooltipContent sideOffset={4} aria-hidden="true">
          <span className={styles.tipKey}>{objectKey}</span>
        </TooltipContent>
      </Tooltip>
    );
  }

  return <Link {...linkProps}>{content}</Link>;
}

export function ObjectRef(props: ObjectRefProps) {
  const t = useTranslations();
  const { variant = "title", space } = props;
  const crumb = space && (
    <span className={styles.crumb}>
      {space}{" "}
      <span className={styles.chevron}>
        <Icon icon={ChevronRight} className={styles.chevronIcon} />
      </span>
    </span>
  );

  if (props.state === "unavailable") {
    return (
      <span
        className={cx(styles.inactive, props.className)}
        data-variant={variant}
        data-state={props.state}
      >
        {crumb}
        {t("ui.shared.objectRef.unavailable", { key: props.objectKey })}
      </span>
    );
  }

  if (props.state === "deleted") {
    return (
      <span
        className={cx(styles.inactive, props.className)}
        data-variant={variant}
        data-state={props.state}
      >
        {crumb}
        {props.objectKey && (
          <span className={styles.key}>{props.objectKey} </span>
        )}
        {t.rich("ui.shared.objectRef.deleted", {
          title: props.title,
          s: (chunks) => (
            <s className={styles.deletedTitle}>
              <bdi>{chunks}</bdi>
            </s>
          ),
        })}
      </span>
    );
  }

  const link = <AvailableRef {...props} />;
  if (variant === "space") {
    return (
      <span className={styles.context}>
        {crumb}
        {link}
      </span>
    );
  }
  return link;
}

export type ObjectRefHeaderProps = Omit<
  PartProps<"h2">,
  "children" | "title"
> & {
  title: string;
  objectKey?: string;
};

export function ObjectRefHeader({
  title,
  objectKey,
  render,
  className,
  ...props
}: ObjectRefHeaderProps) {
  return renderElement(
    "h2",
    mergeProps(
      {
        className: partClassName(styles.header, className),
        children: (
          <>
            {objectKey && <span className={styles.headerKey}>{objectKey}</span>}
            <span>{title}</span>
          </>
        ),
      },
      props,
    ),
    render,
  );
}
