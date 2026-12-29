"use client";

import { useTranslations } from "#translator";
import {
  Copy,
  Ellipsis,
  ImageIcon,
  Link2,
  Unlink,
  type LucideIcon,
} from "lucide-react";
import type { MouseEvent, ReactNode } from "react";
import { useFormats } from "../../../format";
import { Icon } from "../../../icon";
import {
  MarkdownView,
  type MarkdownEntryLink,
} from "../../../patterns/markdown-view";
import { PhoneSheetAction } from "../../../patterns/phone-sheet";
import { Button } from "../../../primitives/button";
import { IconButton } from "../../../primitives/icon-button";
import { Link } from "../../../primitives/link";
import { StatusLine } from "../../shared/status-line";
import {
  Menu,
  MenuContent,
  MenuItem,
  MenuTrigger,
} from "../../../primitives/menu";
import { AttachmentRow, Face, Group, Row } from "../../spaces/space-list/rows";
import {
  PinIconButton,
  PinMoreSheet,
  type RecordPinControls,
} from "../../shared/pin-button";
import { Byline, type BylineProps } from "../byline";
import { Contents, ReadingFold } from "./contents";
import styles from "./reading.module.css";

export function EntryMenu({
  name,
  proposed,
  phone,
  canEdit,
  activity,
  onAction,
  cover,
  actions,
  disabled,
  pin,
}: {
  name: string;
  proposed?: boolean;
  phone?: boolean;
  canEdit: boolean;
  activity: boolean;
  onAction: (action: string) => void;
  cover?: boolean;
  actions?: readonly { id: string; label: string; disabled?: boolean }[];
  disabled?: boolean;
  pin?: RecordPinControls;
}) {
  const t = useTranslations();
  const trigger = (
    <IconButton
      className={styles.tool}
      data-phone={phone || undefined}
      data-on-cover={cover || undefined}
      data-entry-menu=""
      icon={Ellipsis}
      label={t("ui.knowledge.reading.moreFor", { name })}
    />
  );
  const copyLink = {
    id: "/copy-link",
    label: t("ui.knowledge.reading.copyLink"),
  };
  const entryActions: { id: string; label: string; disabled?: boolean }[] = [
    ...(!proposed
      ? [{ id: "/history", label: t("ui.knowledge.reading.history") }]
      : []),
    copyLink,
    ...(canEdit && !proposed
      ? [{ id: "/edit", label: t("ui.knowledge.reading.editEntry"), disabled }]
      : []),
    ...(activity && !proposed
      ? [{ id: "/entry-reads", label: t("ui.knowledge.reading.agentReads") }]
      : []),
    ...(actions ?? []).filter(({ id }) => !pin || id !== "/pin"),
  ];

  if (phone && pin) {
    return (
      <PinMoreSheet
        {...pin}
        trigger={trigger}
        actions={
          <>
            <PhoneSheetAction
              icon={Copy}
              onClick={() => {
                onAction(copyLink.id);
              }}
            >
              {copyLink.label}
            </PhoneSheetAction>
            {entryActions.map(({ id, label, disabled }) =>
              id === copyLink.id ? null : (
                <PhoneSheetAction
                  key={id}
                  disabled={disabled}
                  onClick={() => {
                    onAction(id);
                  }}
                >
                  {label}
                </PhoneSheetAction>
              ),
            )}
          </>
        }
      />
    );
  }

  const menu = (
    <Menu presentation={phone ? "sheet" : "auto"}>
      <MenuTrigger render={trigger} />
      <MenuContent>
        {entryActions.map(({ id, label, disabled }) => (
          <MenuItem
            key={id}
            value={id}
            disabled={disabled}
            onSelect={() => {
              onAction(id);
            }}
          >
            {label}
          </MenuItem>
        ))}
      </MenuContent>
    </Menu>
  );
  return pin ? (
    <div className={styles.entryTools} data-on-cover={cover || undefined}>
      <PinIconButton {...pin} />
      {menu}
    </div>
  ) : (
    menu
  );
}

export interface ReadingLink {
  name: string;
  entryId?: string;
}

export interface ReadingFlagSummary {
  word: string;
  tone: "info" | "risk" | "neutral";
  icon?: LucideIcon;
  reason?: string;
  additional?: readonly string[];
  additionalLabel?: string;
  note?: string;
  action?: {
    label: string;
    onClick: () => void;
    disabled?: boolean;
  };
}

export interface ReadingRelayedMarkNotice {
  text: string;
  actionLabel: string;
  onAction: () => void;
  disabled?: boolean;
}

export interface ReadingProps {
  id: string;
  summary?: string;
  body: string;
  byline: Omit<BylineProps, "phone" | "actions">;
  attachments?: readonly {
    name: string;
    by: string;
    date: string;
    onOpen: () => void;
  }[];
  outgoing: readonly ReadingLink[];
  backlinks: readonly ReadingLink[];
  brokenLinkCount?: number;
  previous?: ReadingLink;
  next?: ReadingLink;
  entries?: Readonly<Record<string, MarkdownEntryLink>>;
  phone?: boolean;
  rule?: boolean;
  spaceName?: string;
  changeWaiting?: boolean;
  /** Overrides the default waiting text when a count is included. */
  changeWaitingText?: string;
  /** Follows the waiting line, for a reader who can reach the change. */
  changeLink?: { label: string; href: string };
  flags?: ReadingFlagSummary;
  relayedMarkNotice?: ReadingRelayedMarkNotice;
  fix?: { text: string; action: string; onFix?: () => void };
  menu?: ReactNode;
  onEntry: (entryId: string) => void;
  onAddress: (href: string) => boolean;
}

function RelatedEntries({
  label,
  links,
  entries,
  onEntry,
}: {
  label: string;
  links: readonly ReadingLink[];
  entries?: ReadingProps["entries"];
  onEntry: ReadingProps["onEntry"];
}) {
  const t = useTranslations();
  const formats = useFormats();
  const broken = links.filter(({ entryId }) => !entryId).length;
  return (
    <Group
      title={
        broken > 0
          ? t("ui.knowledge.reading.linksGroupBroken", {
              label,
              count: formats.number(broken),
            })
          : label
      }
      count={links.length}
    >
      {links.map(({ name, entryId }, index) => {
        const title = entryId ? entries?.[entryId]?.title : undefined;
        const suffix = ` › ${name}`;
        const folders = title?.endsWith(suffix)
          ? title.slice(0, -suffix.length).split(" › ")
          : title?.split(" › ").slice(0, -1);
        return (
          <Row
            key={entryId ?? `${name}:${String(index)}`}
            title={name}
            reason={
              entryId ? folders?.at(-1) : t("ui.knowledge.reading.linkBroken")
            }
            leading={<Icon icon={entryId ? Link2 : Unlink} />}
            openLabel={name}
            onOpen={
              entryId
                ? () => {
                    onEntry(entryId);
                  }
                : undefined
            }
          />
        );
      })}
    </Group>
  );
}

export function Reading({
  id,
  summary,
  body,
  byline,
  attachments,
  phone,
  entries,
  rule,
  spaceName,
  changeWaiting,
  changeWaitingText,
  changeLink,
  flags,
  relayedMarkNotice,
  fix,
  menu,
  outgoing,
  backlinks,
  brokenLinkCount,
  previous,
  next,
  onEntry,
  onAddress,
}: ReadingProps) {
  const t = useTranslations();
  const formats = useFormats();
  const bdi = (value: ReactNode) => <bdi>{value}</bdi>;
  const hasLinks = backlinks.length > 0 || outgoing.length > 0;
  const brokenCount =
    brokenLinkCount ?? outgoing.filter(({ entryId }) => !entryId).length;
  const linksTitle = brokenCount
    ? t("ui.knowledge.reading.linksBroken", {
        count: formats.number(brokenCount),
      })
    : t("ui.knowledge.reading.links");
  const menuInByline = Boolean(
    phone || byline.proposer || (byline.approver && !byline.activity),
  );
  const trailingMenu = !menuInByline && menu;
  const previousId = previous?.entryId;
  const nextId = next?.entryId;
  const text = (
    <Contents entryId={id} phone={phone}>
      <MarkdownView markdown={body} headingLevel={2} entries={entries} />
    </Contents>
  );

  function followAddress(event: MouseEvent) {
    if (
      event.defaultPrevented ||
      event.button !== 0 ||
      event.metaKey ||
      event.ctrlKey ||
      event.shiftKey ||
      event.altKey
    )
      return;
    const href = (event.target as Element).closest("a")?.getAttribute("href");
    if (href && onAddress(href)) event.preventDefault();
  }

  return (
    <div
      className={styles.reading}
      data-phone={phone || undefined}
      data-reading=""
    >
      {summary && (
        <p className={styles.lede} dir="auto">
          {summary}
        </p>
      )}
      <Byline {...byline} phone={phone} actions={menuInByline && menu} />
      {rule && (
        <p className={styles.note}>
          {spaceName
            ? t.rich("ui.knowledge.reading.ruleInSpace", {
                space: spaceName,
                v: bdi,
              })
            : t("ui.knowledge.reading.ruleThisSpace")}
        </p>
      )}
      {changeWaiting && (
        <p className={styles.note}>
          {changeWaitingText ?? t("ui.knowledge.reading.changeWaiting")}
          {changeLink && (
            <>
              {" "}
              <Link
                variant="prose"
                href={changeLink.href}
                onClick={followAddress}
              >
                {changeLink.label}
              </Link>
            </>
          )}
        </p>
      )}
      {relayedMarkNotice && (
        <div className={styles.relayedNotice}>
          <p dir="auto">{relayedMarkNotice.text}</p>
          <Button
            variant="ghost"
            size={phone ? "touch" : "sm"}
            disabled={relayedMarkNotice.disabled}
            onClick={relayedMarkNotice.onAction}
          >
            {relayedMarkNotice.actionLabel}
          </Button>
        </div>
      )}
      {flags ? (
        <div className={styles.flagBar} data-tone={flags.tone}>
          <div className={styles.flagContent}>
            <StatusLine
              phone={phone}
              tone={flags.tone === "neutral" ? "quiet" : flags.tone}
              icon={flags.icon}
              word={flags.word}
              reason={flags.reason}
              additional={
                flags.additional && flags.additional.length > 0 ? (
                  <ul className={styles.flagList}>
                    {flags.additional.map((item) => (
                      <li key={item}>{item}</li>
                    ))}
                  </ul>
                ) : undefined
              }
              additionalLabel={flags.additionalLabel}
            />
            {flags.note && <p className={styles.flagNote}>{flags.note}</p>}
          </div>
          {flags.action && (
            <Button
              variant="secondary"
              size={phone ? "touch" : "md"}
              disabled={flags.action.disabled}
              onClick={flags.action.onClick}
            >
              {flags.action.label}
            </Button>
          )}
        </div>
      ) : (
        fix && (
          <div className={styles.fix}>
            <p dir="auto">{fix.text}</p>
            {fix.onFix && (
              <Button
                variant="secondary"
                size={phone ? "touch" : "md"}
                onClick={fix.onFix}
              >
                {fix.action}
              </Button>
            )}
          </div>
        )
      )}
      <div
        className={
          !hasLinks && trailingMenu ? styles.withEntryTools : undefined
        }
        onClick={followAddress}
      >
        {text}
        {!hasLinks && trailingMenu}
      </div>
      {!!attachments?.length && (
        <Group title={t("ui.knowledge.reading.attachments")}>
          {attachments.map(({ name, by, date, onOpen }, index) => (
            <AttachmentRow
              key={`${name}:${String(index)}`}
              leading={<Icon icon={ImageIcon} />}
              title={name}
              reason={
                <span className={styles.attachmentByline}>
                  {t.rich("ui.knowledge.reading.attachedByLine", {
                    by,
                    date,
                    label: (chunks) => (
                      <span className={styles.attachmentLabel}>{chunks}</span>
                    ),
                    author: (chunks) => (
                      <span className={styles.attachmentAuthor}>{chunks}</span>
                    ),
                    face: () => (
                      <span className={styles.attachmentFace}>
                        <Face name={by} />
                      </span>
                    ),
                    name: (chunks) => (
                      <bdi className={styles.attachmentName}>{chunks}</bdi>
                    ),
                    when: (chunks) => (
                      <span className={styles.attachmentDate}>{chunks}</span>
                    ),
                  })}
                </span>
              }
              onOpen={onOpen}
            />
          ))}
        </Group>
      )}
      {hasLinks && (
        <div className={trailingMenu ? styles.withEntryTools : undefined}>
          <ReadingFold title={linksTitle}>
            <section aria-label={t("ui.knowledge.reading.connectedEntries")}>
              {!!backlinks.length && (
                <RelatedEntries
                  label={t("ui.knowledge.reading.linkedFrom")}
                  links={backlinks}
                  entries={entries}
                  onEntry={onEntry}
                />
              )}
              {!!outgoing.length && (
                <RelatedEntries
                  label={t("ui.knowledge.reading.linksTo")}
                  links={outgoing}
                  entries={entries}
                  onEntry={onEntry}
                />
              )}
            </section>
          </ReadingFold>
          {trailingMenu}
        </div>
      )}
      {!hasLinks && brokenCount > 0 && (
        <p className={styles.note}>{linksTitle}</p>
      )}
      {(previous || next) && (
        <nav
          className={styles.neighbors}
          aria-label={t("ui.knowledge.reading.entriesInFolder")}
        >
          {previous && previousId && (
            <Button
              variant="ghost"
              size={phone ? "touch" : "md"}
              onClick={() => {
                onEntry(previousId);
              }}
            >
              {t.rich("ui.knowledge.reading.previousEntry", {
                name: previous.name,
                v: bdi,
              })}
            </Button>
          )}
          {next && nextId && (
            <Button
              variant="ghost"
              size={phone ? "touch" : "md"}
              onClick={() => {
                onEntry(nextId);
              }}
            >
              {t.rich("ui.knowledge.reading.nextEntry", {
                name: next.name,
                v: bdi,
              })}
            </Button>
          )}
        </nav>
      )}
    </div>
  );
}
