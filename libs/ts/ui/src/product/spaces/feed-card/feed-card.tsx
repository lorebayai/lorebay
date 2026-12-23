"use client";

import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import { BellOff, Check, Ellipsis, type LucideIcon } from "lucide-react";
import { useId, useRef, type ReactNode, type RefObject } from "react";
import { Icon } from "../../../icon";
import { Card } from "../../../primitives/card";
import { IconButton } from "../../../primitives/icon-button";
import {
  Menu,
  MenuContent,
  MenuItem,
  MenuTrigger,
} from "../../../primitives/menu";
import { Tile, type TileProps } from "../../../primitives/tile";
import { Tray, TrayHeader } from "../../../primitives/tray";
import { InlineOverflow } from "../../../styles/inline-overflow";
import { useOverflowProps } from "../../../styles/overflow";
import { partClassName } from "../../../styles/part-class-name";
import styles from "./feed-card.module.css";
import { LtrValue } from "../../../primitives/ltr-value";

type DivProps = Omit<PartProps<"div">, "children">;

export type FeedCardChange = {
  id: string;
  byline: ReactNode;
  sentence: ReactNode;
  figure?: ReactNode;
};

export type CompactFeedCardProps = DivProps & {
  variant: "compact";
  size?: "sm" | "md" | "lg";
  headline: ReactNode;
  kind: string;
  space: string;
  time: ReactNode;
  seen?: boolean;
  actor?: ReactNode;
  byline?: ReactNode;
  status?: ReactNode;
  figure?: ReactNode;
};

type FeedCardHeader = {
  title: string;
  context: string;
  time: ReactNode;
  code?: string;
  contextIcon: LucideIcon;
  tone?: TileProps["tone"];
  seen?: boolean;
};

export type GroupedFeedCardProps = DivProps &
  FeedCardHeader & {
    variant?: "grouped";
    changes: readonly FeedCardChange[];
    onMarkSeen?: () => void;
    muteActor?: string;
    onMute?: () => void;
    /** The feed owner sets this to fold the card away and clears it on undo. */
    muted?: boolean;
  };

export type FeedCardProps = CompactFeedCardProps | GroupedFeedCardProps;

function UnseenDot({ compact = false }: { compact?: boolean }) {
  return (
    <span
      role="img"
      aria-label={compact ? "Not seen yet" : "New"}
      className={styles.unseen}
    />
  );
}

function CompactCard({
  render,
  className,
  variant,
  size = "md",
  headline,
  kind,
  space,
  time,
  seen,
  actor,
  byline,
  status,
  figure,
  ...props
}: CompactFeedCardProps) {
  const meta = (
    <div className={styles.meta}>
      {kind} · {space}
    </div>
  );
  const showActor = size !== "sm";

  return renderElement(
    "div",
    mergeProps(
      {
        className: partClassName(styles.compact, className),
        "data-variant": variant,
        "data-size": size,
        children: (
          <div className={styles.compactLayout}>
            {showActor && actor}
            <div className={styles.compactText}>
              {showActor && (
                <div className={styles.meta}>
                  {byline && <>{byline} · </>}
                  {kind} · {space}
                </div>
              )}
              <div className={styles.headline}>
                <bdi>{headline}</bdi>
              </div>
              {!showActor && meta}
            </div>
            {size === "lg" && figure && (
              <div className={styles.compactFigure}>{figure}</div>
            )}
            {showActor && status && (
              <span className={styles.compactStatus}>{status}</span>
            )}
            <span className={styles.compactTime}>
              <LtrValue>{time}</LtrValue>
            </span>
            {!seen && <UnseenDot compact />}
          </div>
        ),
      },
      props,
    ),
    render,
  );
}

function CardHeader({
  id,
  title,
  context,
  contextIcon,
  time,
  code,
  tone,
  seen,
  actions,
  headingRef,
}: FeedCardHeader & {
  id: string;
  actions?: ReactNode;
  headingRef: RefObject<HTMLHeadingElement | null>;
}) {
  const scrolling = useOverflowProps("inline");
  return (
    <TrayHeader
      className={styles.header}
      heading={
        <div className={styles.headingGroup}>
          <Tile
            size="xs"
            icon={contextIcon}
            tone={tone}
            className={styles.contextMark}
          />
          <h3
            className={styles.heading}
            id={id}
            ref={(element) => {
              headingRef.current = element;
              scrolling.ref(element);
            }}
            tabIndex={scrolling.tabIndex ?? -1}
          >
            {code && <span className={styles.code}>{code}</span>}
            <strong dir="auto">{title}</strong>
            {!seen && <UnseenDot />}
            <span>
              <bdi>{context}</bdi> · <LtrValue>{time}</LtrValue>
            </span>
          </h3>
        </div>
      }
      actions={actions}
    />
  );
}

function CardActions({
  title,
  seen,
  onMarkSeen,
  onMute,
  muteActor,
  headingRef,
}: Pick<
  GroupedFeedCardProps,
  "title" | "seen" | "onMarkSeen" | "onMute" | "muteActor"
> & { headingRef: RefObject<HTMLHeadingElement | null> }) {
  const markSeen = !seen && onMarkSeen;
  const canMute = onMute && muteActor;

  function markCardSeen() {
    const heading = headingRef.current;
    const document = heading?.ownerDocument;
    const before = document?.activeElement;
    onMarkSeen?.();
    if (
      !canMute &&
      (document?.activeElement === before ||
        (document?.activeElement === document?.body && !before?.isConnected))
    ) {
      heading?.focus({ preventScroll: true });
    }
  }

  return (
    <Menu>
      <MenuTrigger
        render={
          <IconButton icon={Ellipsis} label={`More for ${title}`} size="sm" />
        }
      />
      <MenuContent align="end" className={styles.menu}>
        {markSeen && (
          <MenuItem onSelect={markCardSeen}>
            <Icon icon={Check} />
            <span>Mark this card seen</span>
          </MenuItem>
        )}
        {canMute && (
          <MenuItem onSelect={onMute}>
            <Icon icon={BellOff} />
            <span>Mute {muteActor}</span>
          </MenuItem>
        )}
      </MenuContent>
    </Menu>
  );
}

function GroupedCard({
  variant = "grouped",
  render,
  className,
  title,
  context,
  contextIcon,
  time,
  code,
  tone,
  seen,
  changes,
  onMarkSeen,
  muteActor,
  onMute,
  muted = false,
  ...props
}: GroupedFeedCardProps) {
  const headingId = useId();
  const headingRef = useRef<HTMLHeadingElement>(null);

  return renderElement(
    "div",
    mergeProps(
      {
        className: partClassName(styles.group, className),
        "data-variant": variant,
        "data-muted": muted ? "" : undefined,
        inert: muted,
        children: (
          <div className={styles.foldFrame}>
            <Tray aria-labelledby={headingId}>
              <CardHeader
                id={headingId}
                headingRef={headingRef}
                title={title}
                context={context}
                contextIcon={contextIcon}
                time={time}
                code={code}
                tone={tone}
                seen={seen}
                actions={
                  (!seen && onMarkSeen) || (onMute && muteActor) ? (
                    <CardActions
                      title={title}
                      headingRef={headingRef}
                      seen={seen}
                      onMarkSeen={onMarkSeen}
                      onMute={onMute}
                      muteActor={muteActor}
                    />
                  ) : undefined
                }
              />
              <Card className={styles.sheet}>
                <ul className={styles.changes} role="list">
                  {changes.map((change) => (
                    <li key={change.id} className={styles.change}>
                      <div className={styles.text}>
                        <div className={styles.byline}>{change.byline}</div>
                        <InlineOverflow as="div" className={styles.sentence}>
                          {change.sentence}
                        </InlineOverflow>
                      </div>
                      {change.figure && (
                        <div className={styles.figure}>{change.figure}</div>
                      )}
                    </li>
                  ))}
                </ul>
              </Card>
            </Tray>
          </div>
        ),
      },
      props,
    ),
    render,
  );
}

export function FeedCard(props: FeedCardProps) {
  if (props.variant === "compact") return <CompactCard {...props} />;
  return <GroupedCard {...props} />;
}
