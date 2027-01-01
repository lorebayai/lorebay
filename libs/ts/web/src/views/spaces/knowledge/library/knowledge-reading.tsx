import { useLocale, useTranslations } from "#translator";
import { useFormats } from "@lorebay/ui/format";
import {
  markdownLinks,
  resolveMarkdownEntryLink,
} from "@lorebay/ui/markdown-view";
import {
  Reading,
  type ReadingDetailRow,
  type ReadingFixAction,
} from "@lorebay/ui/reading";
import { fileKindIcon } from "../../../../file-kind";
import { AddressStateView } from "../../../../shell/not-found/address-state-view";
import { type RouteNavigation } from "../../../../shell/route-navigation";
import {
  availableMarkNotMe,
  displayCalendarDate,
  displayDate,
  entryFlag,
  knowledgeBacklinks,
  knowledgeLinks,
  provenanceFor,
  type Entry,
  type Folder,
  type Waiting,
} from "./model";

export function hasEntryLinks(
  entry: Entry,
  all: readonly Entry[],
  compare: (first: string, second: string) => number,
): boolean {
  const entries = all.filter(({ proposed, removed }) => !removed && !proposed);
  if (knowledgeBacklinks(entry, entries, compare).length > 0) return true;
  if (entry.linksTo !== undefined) return entry.linksTo.length > 0;
  return [...markdownLinks(entry.body)].some(({ target }) =>
    target.startsWith("entry:"),
  );
}

export interface ChangeLink {
  label: string;
  href: string;
  variant?: "primary" | "quiet";
  open: () => void;
}

export interface WaitingEntryActor {
  name: string;
  bareName?: string;
  harness?: string;
  type: "agent" | "person";
}

export function KnowledgeReading({
  entry,
  hue,
  root,
  all,
  phone,
  activity,
  canFix,
  canEdit = false,
  canWrite = false,
  liveEntry = true,
  role,
  onEntry,
  onAction,
  onFix,
  onMarkUpToDate,
  onReviewDate,
  onNotMeMark,
  notMeDisabled,
  markPending = false,
  waiting,
  waitingActor: entryWaitingActor,
  baseHref,
  destination,
  attachments,
  asOf,
  spaceName,
  provenanceOpen,
  changeLink,
  versionCount,
  onResumeDraft,
  attachmentError,
  phoneSection,
  onClosePhoneSection,
}: {
  entry: Entry;
  hue: Folder["hue"];
  root: Folder;
  all: readonly Entry[];
  phone: boolean;
  activity: boolean;
  canFix: boolean;
  canEdit?: boolean;
  canWrite?: boolean;
  liveEntry?: boolean;
  role?: "owner" | "admin" | "contributor" | "viewer" | null;
  onEntry: (id: string) => void;
  onAction: (action: string) => void;
  onFix: (entry: Entry) => void;
  onMarkUpToDate?: (entry: Entry) => void;
  onReviewDate?: (entry: Entry) => void;
  onNotMeMark?: (entry: Entry, mark: string) => void;
  notMeDisabled?: boolean;
  markPending?: boolean;
  waiting?: Waiting;
  waitingActor?: WaitingEntryActor;
  baseHref: string;
  destination: { base: string; navigation: RouteNavigation };
  attachments?: Entry["attachments"];
  asOf?: string;
  spaceName?: string;
  provenanceOpen?: boolean;
  changeLink?: ChangeLink;
  versionCount?: number;
  onResumeDraft?: () => void;
  attachmentError?: string;
  phoneSection?: "links" | "details";
  onClosePhoneSection?: () => void;
}) {
  const locale = useLocale();
  const t = useTranslations();
  const format = useFormats();
  if (entry.removed) {
    return (
      <AddressStateView
        state="removed"
        phone={phone}
        headingLevel={2}
        title={entry.name}
        hideTitle
        actor={entry.removed.name}
        date={displayDate(locale, entry.removed.date)}
        primaryLabel={t("web.library.reading.openKnowledge")}
        primaryHref={baseHref}
        onDetails={() => {
          onAction("/history");
        }}
      />
    );
  }
  const entries = all.filter(({ proposed, removed }) => !removed && !proposed);
  const visibleIds = new Set(entries.map(({ id }) => id));
  const { addresses, markdown } = knowledgeLinks(
    root,
    baseHref,
    entries,
    destination,
  );
  const byHref = new Map(
    addresses.map(({ entry, href }) => [
      new URL(href, "https://lorebay.example.com").pathname,
      entry.id,
    ]),
  );
  const backlinks = knowledgeBacklinks(entry, entries, format.compare).map(
    ({ id, name }) => ({ entryId: id, name }),
  );
  const inferred = [...markdownLinks(entry.body)].flatMap(
    ({ name, target }) => {
      if (!target.startsWith("entry:")) return [];
      const link = resolveMarkdownEntryLink(
        markdown,
        target.slice("entry:".length),
      );
      return [{ name, entryId: link && byHref.get(link.href) }];
    },
  );
  const outgoing = (entry.linksTo ?? inferred).map(({ name, entryId }) => ({
    name,
    entryId: entryId && visibleIds.has(entryId) ? entryId : undefined,
  }));
  const approved = entry.approver;
  const isLive = liveEntry && !entry.proposed && !entry.removed;
  const canMarkNow = isLive && canWrite && entry.canMark === true;
  const showOwnPartyNote =
    isLive && canWrite && role === "contributor" && entry.canMark === false;
  const canSetReviewDate =
    isLive && canWrite && (role === "owner" || role === "admin");
  const notMeMark = isLive && canWrite ? availableMarkNotMe(entry) : undefined;
  const serverFlags = entry.flags;
  const waitingFlag = serverFlags?.find(
    ({ flag }) => flag === "change_waiting",
  );
  const showChangeWaiting =
    !entry.proposed &&
    (entry.changeWaiting ??
      (Boolean(entry.waitingChanges) || Boolean(waitingFlag)));
  const waitingActor = showChangeWaiting
    ? (entryWaitingActor ??
      (waiting?.actor
        ? {
            name: waiting.actor,
            bareName: waiting.bareName,
            harness: waiting.harness,
            type:
              waiting.agent === false
                ? ("person" as const)
                : ("agent" as const),
          }
        : undefined))
    : undefined;
  const changeWaitingText =
    showChangeWaiting && waitingFlag
      ? t("web.library.reading.changeWaitingCount", {
          count: waitingFlag.count ?? 1,
        })
      : undefined;
  const hasWaitingPrimary = Boolean(
    showChangeWaiting && changeLink && changeLink.variant !== "quiet",
  );

  const serverBroken = serverFlags?.find(({ flag }) => flag === "broken_link");
  const serverReviewDue = Boolean(
    serverFlags?.some(({ flag }) => flag === "review_date_passed"),
  );
  const fallbackFlag = serverFlags
    ? undefined
    : entryFlag({ ...entry, linksTo: outgoing }, asOf);
  const hasBrokenLinks =
    Boolean(serverBroken) || fallbackFlag === "broken-links";
  const hasReviewDue =
    !hasBrokenLinks && (serverReviewDue || fallbackFlag === "review-due");
  const broken =
    serverBroken?.count ??
    entry.brokenLinkCount ??
    outgoing.filter(({ entryId }) => !entryId).length;

  let fix:
    | {
        text: string;
        actions?: readonly ReadingFixAction[];
      }
    | undefined;
  if (hasBrokenLinks) {
    fix = {
      text: t("web.library.reading.linksBroken", { count: broken }),
      actions: canFix
        ? [
            {
              label: t("web.library.reading.fixLinks"),
              variant: hasWaitingPrimary ? "secondary" : "primary",
              onClick: () => {
                onFix({ ...entry, flag: "broken-links" });
              },
            },
          ]
        : undefined,
    };
  } else if (hasReviewDue) {
    const actions: ReadingFixAction[] = [];
    if (canEdit && canWrite && isLive) {
      actions.push({
        label: t("web.library.reading.editEntry"),
        variant: "secondary",
        onClick: () => {
          onAction("/edit");
        },
      });
    }
    if (canMarkNow && onMarkUpToDate) {
      actions.push({
        label: t("web.library.reading.markUpToDate"),
        variant: hasWaitingPrimary ? "secondary" : "primary",
        disabled: markPending,
        onClick: () => {
          onMarkUpToDate(entry);
        },
      });
    } else if (!canMarkNow && !showOwnPartyNote && canFix && !canEdit) {
      actions.push({
        label: t("web.library.reading.markUpToDate"),
        variant: hasWaitingPrimary ? "secondary" : "primary",
        onClick: () => {
          onFix({ ...entry, flag: "review-due" });
        },
      });
    }
    fix = {
      text: t("web.library.reading.isStillRight"),
      actions: actions.length > 0 ? actions : undefined,
    };
  }

  const summary =
    entry.proposed && entry.summary === entry.body ? undefined : entry.summary;
  const putBack = entry.putBack
    ? entry.putBack.change === "taken_back"
      ? t("web.library.reading.versionInForceAgain", {
          person: `\u2068${entry.putBack.name}\u2069`,
          version: entry.putBack.fromVersion,
          takenBack: entry.putBack.version,
        })
      : t("web.library.reading.restoredBy", {
          person: `\u2068${entry.putBack.name}\u2069`,
          date: displayDate(locale, entry.putBack.date),
        })
    : undefined;
  const markedLabel = t("web.library.provenance.markedUpToDateBy");
  const provenanceRows = provenanceFor(t, locale, entry, putBack).map((row) =>
    row.label === markedLabel && notMeMark && onNotMeMark
      ? {
          ...row,
          action: {
            label: t("web.library.reading.notMe"),
            disabled: notMeDisabled,
            onClick: () => {
              onNotMeMark(entry, notMeMark);
            },
          },
        }
      : row,
  );
  const detailRows: ReadingDetailRow[] = [];
  if (entry.reviewBy || canSetReviewDate) {
    detailRows.push({
      label: t("web.library.reading.reviewDateLabel"),
      value: entry.reviewBy
        ? displayCalendarDate(locale, entry.reviewBy, true)
        : t("web.library.reading.noReviewDate"),
      action:
        canSetReviewDate && onReviewDate
          ? {
              label: entry.reviewBy
                ? t("web.library.reading.changeReviewDate")
                : t("web.library.reading.setReviewDateAction"),
              onClick: () => {
                onReviewDate(entry);
              },
            }
          : undefined,
    });
  }
  if (entry.agentReads && entry.agentReads.reads > 0) {
    detailRows.push({
      label: t("web.library.reading.agentReadsLabel"),
      value:
        entry.agentReads.tasks > 0
          ? t("web.library.reading.agentReadsNoTasks", {
              reads: entry.agentReads.reads,
              days: entry.agentReads.days,
            })
          : t("web.library.reading.agentReadsValue", {
              reads: entry.agentReads.reads,
              tasks: entry.agentReads.tasks,
              days: entry.agentReads.days,
            }),
    });
  }
  if (entry.version !== undefined) {
    detailRows.push({
      label: t("web.library.reading.versionLabel"),
      value: format.number(entry.version),
    });
  }
  if (entry.key) {
    detailRows.push({
      label: t("web.library.reading.keyLabel"),
      value: <bdi>{entry.key}</bdi>,
    });
  }
  return (
    <Reading
      id={entry.id}
      hue={hue}
      summary={summary}
      body={entry.body}
      attachments={attachments?.map(({ name, href, by, date }) => ({
        name,
        icon: fileKindIcon(name),
        by,
        date,
        onOpen: () => {
          onAction(href);
        },
      }))}
      phone={phone}
      byline={{
        author: entry.writtenBy && {
          ...entry.writtenBy,
          date: displayDate(
            locale,
            entry.writtenBy.isoDate ?? entry.writtenBy.date,
          ),
        },
        approver: approved && {
          ...approved,
          date: displayDate(locale, approved.isoDate ?? approved.date),
        },
        putBack,
        provenance: provenanceRows,
        defaultProvenanceOpen: provenanceOpen,
        activity:
          activity && !entry.proposed
            ? {
                counts: entry.dailyReads,
                readsInTasks: entry.readsInTasks,
                onOpen: () => {
                  onAction("/entry-reads");
                },
              }
            : undefined,
        proposer:
          entry.proposed && waiting?.actor
            ? { ...waiting, actor: waiting.actor }
            : undefined,
      }}
      versionCount={versionCount}
      onVersions={
        entry.proposed
          ? undefined
          : () => {
              onAction("/history");
            }
      }
      detailRows={detailRows.length > 0 ? detailRows : undefined}
      detailsNote={
        showOwnPartyNote ? t("web.library.reading.ownPartyRefusal") : undefined
      }
      entries={markdown}
      rule={entry.rule && !entry.proposed}
      spaceName={spaceName}
      changeWaiting={showChangeWaiting}
      changeWaitingText={changeWaitingText}
      changeWaitingActor={waitingActor}
      changeLink={
        changeLink && {
          label: changeLink.label,
          href: changeLink.href,
          variant: changeLink.variant,
        }
      }
      onResumeDraft={onResumeDraft}
      usedByTasks={
        entry.agentReads && entry.agentReads.tasks > 0
          ? entry.agentReads.tasks
          : undefined
      }
      attachmentError={attachmentError}
      phoneSection={phoneSection}
      onClosePhoneSection={onClosePhoneSection}
      fix={fix}
      outgoing={outgoing}
      backlinks={backlinks}
      brokenLinkCount={entry.brokenLinkCount}
      onEntry={onEntry}
      onAddress={(href) => {
        if (changeLink && href === changeLink.href) {
          changeLink.open();
          return true;
        }
        const id = byHref.get(href);
        if (!id) return false;
        onEntry(id);
        return true;
      }}
    />
  );
}
