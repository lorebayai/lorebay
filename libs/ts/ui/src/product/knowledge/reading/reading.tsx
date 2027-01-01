"use client";

import { useTranslations } from "#translator";
import {
  ChevronRight,
  Ellipsis,
  Link2,
  Unlink,
  type LucideIcon,
} from "lucide-react";
import {
  Fragment,
  useLayoutEffect,
  useRef,
  useState,
  type MouseEvent,
  type ReactNode,
} from "react";
import { useFormats } from "../../../format";
import { Icon } from "../../../icon";
import {
  MarkdownView,
  type MarkdownEntryLink,
} from "../../../patterns/markdown-view";
import { PhoneSheetAction } from "../../../patterns/phone-sheet";
import { Button } from "../../../primitives/button";
import { FormSheet } from "../../../primitives/dialog/form-sheet";
import { IconButton } from "../../../primitives/icon-button";
import {
  Menu,
  MenuContent,
  MenuItem,
  MenuSeparator,
  MenuTrigger,
} from "../../../primitives/menu";
import { Notice } from "../../../primitives/notice";
import { cx } from "../../../styles/cx";
import { Agent, Face, Group, Row } from "../../spaces/space-list/rows";
import {
  PinIconButton,
  PinMoreSheet,
  type RecordPinControls,
} from "../../shared/pin-button";
import { Byline, type BylineProps } from "../byline";
import { ProvenanceDetails, ReadCount } from "../byline/byline";
import type { CoverHue } from "../cover/cover";
import { coverColors } from "../cover/cover-colors";
import { Contents, ReadingFold } from "./contents";
import { EntryAttachments } from "./attachments";
import styles from "./reading.module.css";

export function EntryMenu({
  name,
  proposed,
  phone,
  showHistory = true,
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
  showHistory?: boolean;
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
  const entryActions = [
    ...(canEdit && !proposed
      ? [{ id: "/edit", label: t("ui.knowledge.reading.editEntry"), disabled }]
      : []),
    ...(actions ?? []).filter(({ id }) => !pin || id !== "/pin"),
    { id: "/copy-link", label: t("ui.knowledge.reading.copyLink") },
    ...(!proposed && showHistory
      ? [{ id: "/history", label: t("ui.knowledge.reading.history") }]
      : []),
    ...(activity && !proposed
      ? [{ id: "/entry-reads", label: t("ui.knowledge.reading.agentReads") }]
      : []),
  ].sort((a, b) => {
    const rank = (id: string) =>
      id === "/erase" ? 2 : id === "/remove" ? 1 : 0;
    return rank(a.id) - rank(b.id);
  });
  const primary = ["/edit", "/search", "/copy-link"];
  const reading = [
    "/phone-links",
    "/history",
    "/phone-details",
    "/entry-reads",
    "/phone-used-by",
    "/mark-up-to-date",
    "/review-date",
  ];
  const destructive = ["/remove", "/erase"];
  const ordered = (ids: string[]) =>
    ids.flatMap((id) => entryActions.filter((action) => action.id === id));
  const groups = phone
    ? [
        [
          ...ordered(primary),
          ...entryActions.filter(
            ({ id }) =>
              !primary.includes(id) &&
              !reading.includes(id) &&
              !destructive.includes(id),
          ),
        ],
        ordered(reading),
        ordered(destructive),
      ].filter((group) => group.length)
    : [entryActions];

  if (phone && pin) {
    return (
      <PinMoreSheet
        {...pin}
        trigger={trigger}
        actions={groups.map((group, index) => (
          <Fragment key={group[0]?.id}>
            {index > 0 && <hr />}
            {group.map(({ id, label, disabled }) => (
              <PhoneSheetAction
                key={id}
                disabled={disabled}
                onClick={() => {
                  onAction(id);
                }}
              >
                {label}
              </PhoneSheetAction>
            ))}
          </Fragment>
        ))}
      />
    );
  }

  const menu = (
    <Menu presentation={phone ? "sheet" : "auto"}>
      <MenuTrigger render={trigger} />
      <MenuContent>
        {groups.map((group, index) => (
          <Fragment key={group[0]?.id}>
            {index > 0 && <MenuSeparator />}
            {group.map(({ id, label, disabled }) => (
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
          </Fragment>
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

export interface ReadingFixAction {
  label: string;
  onClick: () => void;
  variant?: "primary" | "secondary";
  disabled?: boolean;
}

export interface ReadingDetailRow {
  label: string;
  value: ReactNode;
  action?: {
    label: string;
    onClick: () => void;
    disabled?: boolean;
  };
}

export interface ReadingProps {
  id: string;
  /** The folder's color. */
  hue: CoverHue;
  summary?: string;
  body: string;
  byline: Omit<BylineProps, "phone" | "actions">;
  attachments?: readonly {
    name: string;
    icon?: LucideIcon;
    by: string;
    date: string;
    onOpen: () => void;
  }[];
  outgoing: readonly ReadingLink[];
  backlinks: readonly ReadingLink[];
  brokenLinkCount?: number;
  entries?: Readonly<Record<string, MarkdownEntryLink>>;
  phone?: boolean;
  rule?: boolean;
  spaceName?: string;
  changeWaiting?: boolean;
  /** Overrides the default waiting text when a count is included. */
  changeWaitingText?: string;
  /** Who sent the waiting change, shown with face or agent tool mark when known. */
  changeWaitingActor?: {
    name: string;
    bareName?: string;
    harness?: string;
    type?: "agent" | "person";
  };
  /** The waiting band's button, for a reader who may review, or quiet link for the sender. */
  changeLink?: {
    label: string;
    href: string;
    variant?: "primary" | "quiet";
  };
  /** When set, shows the local draft band above the byline to resume editing. */
  onResumeDraft?: () => void;
  /** Read-only count of tasks that read this entry. */
  usedByTasks?: number;
  /** Shown beside attachments when opening an attachment fails (for example offline). */
  attachmentError?: string;
  /** On phone, opens a secondary section in a bottom sheet instead of rendering rows inline. */
  phoneSection?: "links" | "details";
  onClosePhoneSection?: () => void;
  fix?: {
    text: string;
    action?: string;
    onFix?: () => void;
    actions?: readonly ReadingFixAction[];
  };
  menu?: ReactNode;
  detailRows?: readonly ReadingDetailRow[];
  detailsNote?: string;
  details?: ReactNode;
  versionCount?: number;
  onVersions?: () => void;
  onEntry: (entryId: string) => void;
  onAddress: (href: string) => boolean;
}

function RelatedEntries({
  label,
  links,
  showCount,
  entries,
  onEntry,
  flat,
}: {
  label: string;
  links: readonly ReadingLink[];
  showCount: boolean;
  flat: boolean;
  entries?: ReadingProps["entries"];
  onEntry: ReadingProps["onEntry"];
}) {
  const t = useTranslations();
  const formats = useFormats();
  const broken = links.filter(({ entryId }) => !entryId).length;
  const heading =
    broken > 0
      ? t("ui.knowledge.reading.linksGroupBroken", {
          label,
          count: formats.number(broken),
        })
      : label;
  if (flat) {
    return (
      <>
        {showCount && <h4 className={styles.linksHeading}>{heading}</h4>}
        <ul className={styles.flatLinks}>
          {links.map(({ name, entryId }, index) => (
            <li key={entryId ?? `${name}:${String(index)}`}>
              {entryId ? (
                <Button
                  variant="ghost"
                  size="md"
                  onClick={() => {
                    onEntry(entryId);
                  }}
                >
                  {name}
                </Button>
              ) : (
                <span dir="auto">
                  {name} · {t("ui.knowledge.reading.linkBroken")}
                </span>
              )}
            </li>
          ))}
        </ul>
      </>
    );
  }
  return (
    <Group title={heading} count={showCount ? links.length : undefined}>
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
  hue,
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
  changeWaitingActor,
  changeLink,
  onResumeDraft,
  usedByTasks,
  attachmentError,
  phoneSection,
  onClosePhoneSection,
  fix,
  menu,
  detailRows,
  detailsNote,
  details,
  versionCount,
  onVersions,
  outgoing,
  backlinks,
  brokenLinkCount,
  onEntry,
  onAddress,
}: ReadingProps) {
  const t = useTranslations();
  const formats = useFormats();
  const bodyRef = useRef<HTMLDivElement>(null);
  const readingRef = useRef<HTMLDivElement>(null);
  const [wide, setWide] = useState(false);
  useLayoutEffect(() => {
    const element = readingRef.current;
    if (!element) return;
    const pane = element.closest("[data-knowledge-pane]");
    const measure = () => {
      setWide(!phone && (pane?.clientWidth ?? 0) >= 1000);
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(pane ?? element);
    return () => {
      observer.disconnect();
    };
  }, [phone]);
  const bdi = (value: ReactNode) => <bdi>{value}</bdi>;
  const ruleLine = rule && (
    <p className={styles.note}>
      {spaceName
        ? t.rich("ui.knowledge.reading.ruleInSpace", {
            space: spaceName,
            v: bdi,
          })
        : t("ui.knowledge.reading.ruleThisSpace")}
    </p>
  );
  const hasLinks = backlinks.length > 0 || outgoing.length > 0;
  const brokenCount =
    brokenLinkCount ?? outgoing.filter(({ entryId }) => !entryId).length;
  const showLinkGroupCounts =
    brokenCount > 0 || (backlinks.length > 0 && outgoing.length > 0);
  const linksTitle = brokenCount
    ? t("ui.knowledge.reading.linksBroken", {
        count: formats.number(brokenCount),
      })
    : t("ui.knowledge.reading.linkCount", {
        count: formats.number(backlinks.length + outgoing.length),
      });
  const menuInByline = Boolean(
    phone || byline.proposer || (byline.approver && !byline.activity),
  );
  const trailingMenu = !menuInByline && menu;
  const text = (
    <div ref={bodyRef} className={styles.body}>
      <MarkdownView
        className={styles.prose}
        markdown={body}
        headingLevel={2}
        entries={entries}
      />
    </div>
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

  const fixActions: readonly ReadingFixAction[] =
    fix?.actions ??
    (fix?.onFix && fix.action
      ? [{ label: fix.action, onClick: fix.onFix, variant: "secondary" }]
      : []);

  const linksSectionContent = (
    <section aria-label={t("ui.knowledge.reading.connectedEntries")}>
      {!!backlinks.length && (
        <RelatedEntries
          label={t("ui.knowledge.reading.linkedFrom")}
          links={backlinks}
          showCount={showLinkGroupCounts}
          flat={wide}
          entries={entries}
          onEntry={(entryId) => {
            onClosePhoneSection?.();
            onEntry(entryId);
          }}
        />
      )}
      {!!outgoing.length && (
        <RelatedEntries
          label={t("ui.knowledge.reading.linksTo")}
          links={outgoing}
          showCount={showLinkGroupCounts}
          flat={wide}
          entries={entries}
          onEntry={(entryId) => {
            onClosePhoneSection?.();
            onEntry(entryId);
          }}
        />
      )}
    </section>
  );
  const hasDetailsSection = Boolean(
    summary ||
    detailRows?.length ||
    detailsNote ||
    byline.provenance.length > 0 ||
    byline.activity ||
    details,
  );
  const usedByElement =
    usedByTasks !== undefined && usedByTasks > 0 ? (
      <div className={styles.usedBy} data-wide={wide || undefined}>
        <span>{t("ui.knowledge.reading.usedBy")}</span>
        <span>
          {t("ui.knowledge.reading.usedByTasks", {
            count: usedByTasks,
            formatted: formats.number(usedByTasks),
          })}
        </span>
      </div>
    ) : undefined;
  const detailsSectionContent = (
    <div className={styles.detailsBody}>
      {phone && usedByElement}
      {summary && (
        <p className={styles.lede} dir="auto">
          {summary}
        </p>
      )}
      {detailRows && detailRows.length > 0 && (
        <dl className={styles.detailRows}>
          {detailRows.map((row) => (
            <div key={row.label} className={styles.detailRow}>
              <dt>{row.label}</dt>
              <dd>
                <span>{row.value}</span>
                {row.action && (
                  <Button
                    variant="ghost"
                    size={phone ? "touch" : "sm"}
                    disabled={row.action.disabled}
                    onClick={row.action.onClick}
                  >
                    {row.action.label}
                  </Button>
                )}
              </dd>
            </div>
          ))}
        </dl>
      )}
      {detailsNote && <p className={styles.note}>{detailsNote}</p>}
      {byline.provenance.length > 0 && (
        <ProvenanceDetails rows={byline.provenance} phone={phone} />
      )}
      {byline.activity && (
        <ReadCount activity={byline.activity} phone={phone} chart={false} />
      )}
      {details}
    </div>
  );

  return (
    <div
      ref={readingRef}
      className={styles.reading}
      data-phone={phone || undefined}
      data-reading=""
    >
      <div className={styles.intro}>
        {changeWaiting && (
          <>
            {ruleLine}
            <div className={cx(styles.waiting, coverColors(hue))}>
              {changeWaitingActor && (
                <span className={styles.waitingActor}>
                  {changeWaitingActor.type === "person" ? (
                    <Face name={changeWaitingActor.name} />
                  ) : (
                    <Agent
                      name={changeWaitingActor.name}
                      bareName={changeWaitingActor.bareName}
                      harness={changeWaitingActor.harness}
                    />
                  )}
                </span>
              )}
              <p>
                {changeWaitingActor
                  ? t.rich("ui.knowledge.reading.wantsToChange", {
                      actor:
                        changeWaitingActor.bareName ?? changeWaitingActor.name,
                      name: (chunks) => <bdi>{chunks}</bdi>,
                    })
                  : (changeWaitingText ??
                    t(
                      phone
                        ? "ui.knowledge.reading.changeWaitingShort"
                        : "ui.knowledge.reading.changeWaiting",
                    ))}
              </p>
              {changeLink &&
                (changeLink.variant === "quiet" ? (
                  <a
                    className={styles.waitingQuietLink}
                    href={changeLink.href}
                    onClick={followAddress}
                  >
                    {changeLink.label}
                  </a>
                ) : (
                  <Button
                    variant="primary"
                    size="md"
                    render={<a href={changeLink.href} />}
                    onClick={followAddress}
                  >
                    {changeLink.label}
                  </Button>
                ))}
            </div>
          </>
        )}
        {onResumeDraft && (
          <div className={styles.draftBand}>
            <p>{t("ui.knowledge.reading.yourDraft")}</p>
            <Button
              variant="secondary"
              size={phone ? "touch" : "md"}
              onClick={onResumeDraft}
            >
              {t("ui.knowledge.reading.goOn")}
            </Button>
          </div>
        )}
        <Byline
          {...byline}
          compact
          phone={phone}
          actions={menuInByline && menu}
        />
        {!changeWaiting && ruleLine}
        {fix && (
          <div className={styles.fix}>
            <p dir="auto">{fix.text}</p>
            {fixActions.length > 0 && (
              <div className={styles.fixActions}>
                {fixActions.map((item) => (
                  <Button
                    key={item.label}
                    variant={item.variant ?? "secondary"}
                    size={phone ? "touch" : "md"}
                    disabled={item.disabled}
                    onClick={item.onClick}
                  >
                    {item.label}
                  </Button>
                ))}
              </div>
            )}
          </div>
        )}
      </div>
      <div className={styles.article} onClick={followAddress}>
        {text}
        {!hasLinks && trailingMenu}
        {attachmentError && (
          <Notice tone="warning" role="status">
            {attachmentError}
          </Notice>
        )}
        {!!attachments?.length && (
          <EntryAttachments attachments={attachments} />
        )}
      </div>
      {!phone ? (
        <aside className={styles.sideSections}>
          <Contents
            entryId={id}
            body={bodyRef}
            markdown={body}
            phone={phone}
            wide={wide}
          />
          <div className={styles.endSections}>
            {hasLinks && (
              <div className={trailingMenu ? styles.withEntryTools : undefined}>
                <ReadingFold title={linksTitle} alwaysOpen={wide}>
                  {linksSectionContent}
                </ReadingFold>
                {trailingMenu}
              </div>
            )}
            {!hasLinks && brokenCount > 0 && (
              <p className={styles.note}>{linksTitle}</p>
            )}
            {usedByElement}
            {onVersions && (
              <Button
                variant="ghost"
                className={styles.versions}
                onClick={onVersions}
              >
                <span className={styles.versionsContent}>
                  {wide && versionCount !== undefined ? (
                    <>
                      <span>{t("ui.knowledge.reading.versions")}</span>
                      <span className={styles.versionsCount}>
                        {formats.number(versionCount)}
                      </span>
                    </>
                  ) : (
                    <>
                      {versionCount === undefined
                        ? t("ui.knowledge.reading.versions")
                        : t("ui.knowledge.reading.versionsCount", {
                            count: formats.number(versionCount),
                          })}
                      <Icon icon={ChevronRight} size="sm" />
                    </>
                  )}
                </span>
              </Button>
            )}
            {hasDetailsSection && (
              <ReadingFold
                title={t("ui.knowledge.reading.details")}
                open={byline.defaultProvenanceOpen || undefined}
              >
                {detailsSectionContent}
              </ReadingFold>
            )}
          </div>
        </aside>
      ) : (
        <>
          <Contents
            entryId={id}
            body={bodyRef}
            markdown={body}
            phone={phone}
            wide={wide}
          />
          {phoneSection && onClosePhoneSection && (
            <FormSheet
              title={
                phoneSection === "links"
                  ? linksTitle
                  : t("ui.knowledge.reading.details")
              }
              onClose={onClosePhoneSection}
            >
              {phoneSection === "links"
                ? linksSectionContent
                : detailsSectionContent}
            </FormSheet>
          )}
        </>
      )}
    </div>
  );
}
