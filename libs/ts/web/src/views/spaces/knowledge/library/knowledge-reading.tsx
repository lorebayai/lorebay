import { useLocale, useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import { useFormats } from "@lorebay/ui/format";
import type { Translate } from "@lorebay/ui/messages";
import {
  Reading,
  type ReadingFlagSummary,
  type ReadingRelayedMarkNotice,
} from "@lorebay/ui/reading";
import { Clock, GitPullRequest, TriangleAlert } from "lucide-react";
import type { KnowledgeFlag } from "../../../../api/knowledge";
import { type RouteNavigation } from "../../../../shell/route-navigation";
import {
  availableMarkNotMe,
  compareNames,
  displayCalendarDate,
  displayDate,
  entryFlag,
  knowledgeBacklinks,
  knowledgeLinks,
  listedEntries,
  provenanceFor,
  type Entry,
  type Folder,
  type Waiting,
} from "./model";
import styles from "./knowledge-view.module.css";

export interface ChangeLink {
  label: string;
  href: string;
  open: () => void;
}

function readingFlagText(
  t: Translate,
  flag: KnowledgeFlag,
  locale: string,
  reviewDate?: string,
): {
  word: string;
  tone: ReadingFlagSummary["tone"];
  icon: ReadingFlagSummary["icon"];
} {
  switch (flag.flag) {
    case "change_waiting":
      return {
        word: t("web.library.reading.flagReasonWaiting", {
          count: flag.count ?? 1,
        }),
        tone: "info",
        icon: GitPullRequest,
      };
    case "broken_link":
      return {
        word: t("web.library.reading.flagReasonBroken", {
          count: flag.count ?? 1,
        }),
        tone: "risk",
        icon: TriangleAlert,
      };
    case "review_date_passed":
      if (reviewDate) {
        return {
          word: t("web.library.reading.flagReasonReviewDatePassedOn", {
            date: displayCalendarDate(locale, reviewDate),
          }),
          tone: "neutral",
          icon: Clock,
        };
      }
      return {
        word: flag.label || t("web.library.reading.flagReasonReviewDatePassed"),
        tone: "neutral",
        icon: Clock,
      };
    default:
      return {
        word: flag.label || flag.flag,
        tone: "neutral",
        icon: Clock,
      };
  }
}

export function KnowledgeReading({
  entry,
  root,
  folder,
  all,
  phone,
  activity,
  canFix,
  canWrite = false,
  liveEntry = true,
  role,
  onEntry,
  onAction,
  onFix,
  onMarkUpToDate,
  onReviewDate,
  onNotMeMark,
  markPending = false,
  waiting,
  baseHref,
  destination,
  attachmentHref,
  asOf,
  spaceName,
  provenanceOpen,
  changeLink,
}: {
  entry: Entry;
  root: Folder;
  folder: Folder;
  all: readonly Entry[];
  phone: boolean;
  activity: boolean;
  canFix: boolean;
  canWrite?: boolean;
  liveEntry?: boolean;
  role?: "owner" | "admin" | "contributor" | "viewer" | null;
  onEntry: (id: string) => void;
  onAction: (action: string) => void;
  onFix: (entry: Entry) => void;
  onMarkUpToDate?: (entry: Entry) => void;
  onReviewDate?: (entry: Entry) => void;
  onNotMeMark?: (entry: Entry, mark: string) => void;
  markPending?: boolean;
  waiting?: Waiting;
  baseHref: string;
  destination: { base: string; navigation: RouteNavigation };
  attachmentHref?: string;
  asOf?: string;
  spaceName?: string;
  provenanceOpen?: boolean;
  changeLink?: ChangeLink;
}) {
  const locale = useLocale();
  const t = useTranslations();
  const format = useFormats();
  if (entry.removed) {
    return (
      <section className={styles.removed}>
        <p>
          {t.rich("web.library.reading.removedBy", {
            name: entry.removed.name,
            date: displayDate(locale, entry.removed.date),
            person: (chunks) => <bdi>{chunks}</bdi>,
          })}
        </p>
        <Button
          variant="secondary"
          size={phone ? "touch" : "lg"}
          onClick={() => {
            onAction("/history");
          }}
        >
          {t("web.library.reading.history")}
        </Button>
      </section>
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
  const outgoing = (entry.linksTo ?? []).map(({ name, entryId }) => ({
    name,
    entryId: entryId && visibleIds.has(entryId) ? entryId : undefined,
  }));
  const siblings = listedEntries(folder, false).sort((a, b) =>
    compareNames(a, b, format.compare),
  );
  const index = siblings.findIndex(({ id }) => id === entry.id);
  const neighbor = (item?: Entry) =>
    item && { entryId: item.id, name: item.name };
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
      Boolean(entry.waitingChanges) ??
      Boolean(waitingFlag));
  const changeWaitingText =
    showChangeWaiting && waitingFlag
      ? t("web.library.reading.changeWaitingCount", {
          count: waitingFlag.count ?? 1,
        })
      : undefined;
  const displayFlags =
    showChangeWaiting && serverFlags
      ? serverFlags.filter(({ flag }) => flag !== "change_waiting")
      : serverFlags;
  const hasReviewDatePassed = Boolean(
    displayFlags?.some(({ flag }) => flag === "review_date_passed"),
  );
  const flagsSummary: ReadingFlagSummary | undefined =
    displayFlags && displayFlags.length > 0
      ? (() => {
          const [primary, ...extra] = displayFlags;
          if (!primary) return undefined;
          const mapped = readingFlagText(t, primary, locale, entry.reviewBy);
          const extraTexts = extra.map(
            (item) => readingFlagText(t, item, locale, entry.reviewBy).word,
          );
          return {
            word: mapped.word,
            tone: mapped.tone,
            icon: mapped.icon,
            additional: extraTexts.length > 0 ? extraTexts : undefined,
            additionalLabel:
              extraTexts.length > 0
                ? t("web.library.reading.flagMoreCount", {
                    count: extraTexts.length,
                  })
                : undefined,
            note:
              hasReviewDatePassed && showOwnPartyNote
                ? t("web.library.reading.ownPartyRefusal")
                : undefined,
            action:
              hasReviewDatePassed && canMarkNow && onMarkUpToDate
                ? {
                    label: t("web.library.reading.markUpToDate"),
                    disabled: markPending,
                    onClick: () => {
                      onMarkUpToDate(entry);
                    },
                  }
                : undefined,
          };
        })()
      : undefined;

  const flag =
    !serverFlags &&
    activity &&
    entryFlag({ ...entry, linksTo: outgoing }, asOf);
  const broken = outgoing.filter(({ entryId }) => !entryId).length;
  const fix = flag
    ? {
        text:
          flag === "broken-links"
            ? t("web.library.reading.linksBroken", { count: broken })
            : t("web.library.reading.reviewDatePassed", {
                hasDate: entry.reviewBy ? "yes" : "no",
                date: entry.reviewBy
                  ? displayDate(locale, entry.reviewBy).replaceAll(
                      " ",
                      "\u00a0",
                    )
                  : "",
              }),
        action:
          flag === "broken-links"
            ? t("web.library.reading.fixLinks")
            : t("web.library.reading.markUpToDate"),
        onFix: canFix
          ? () => {
              onFix({ ...entry, flag });
            }
          : undefined,
      }
    : undefined;
  const relayedMarkNotice: ReadingRelayedMarkNotice | undefined =
    notMeMark && onNotMeMark && entry.markedUpToDate?.relayedBy
      ? {
          text: t("web.library.reading.relayedMarkNotice", {
            agent: `\u2068${entry.markedUpToDate.relayedBy.name}\u2069`,
          }),
          actionLabel: t("web.library.reading.notMe"),
          onAction: () => {
            onNotMeMark(entry, notMeMark);
          },
        }
      : undefined;
  const summary =
    entry.proposed && entry.summary === entry.body ? undefined : entry.summary;
  const attachment = attachmentHref ? entry.attachment : undefined;
  const putBack = entry.putBack
    ? entry.putBack.change === "taken_back"
      ? t("web.library.reading.versionInForceAgain", {
          person: `\u2068${entry.putBack.name}\u2069`,
          version: entry.putBack.version - 1,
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
            onClick: () => {
              onNotMeMark(entry, notMeMark);
            },
          },
        }
      : row,
  );
  const reviewDateDetail =
    entry.reviewBy || canSetReviewDate
      ? {
          label: t("web.library.reading.setReviewDate"),
          value: entry.reviewBy
            ? displayCalendarDate(locale, entry.reviewBy, true)
            : undefined,
          emptyLabel: t("web.library.reading.noReviewDate"),
          action:
            canSetReviewDate && onReviewDate
              ? {
                  label: t("web.library.reading.setReviewDate"),
                  onClick: () => {
                    onReviewDate(entry);
                  },
                }
              : undefined,
        }
      : undefined;
  const bylineActivity =
    entry.agentReads && !entry.proposed
      ? {
          totalReads: entry.agentReads.reads,
          days: entry.agentReads.days,
          readsInTasks: entry.agentReads.tasks,
        }
      : activity && !entry.proposed
        ? {
            counts: entry.dailyReads,
            readsInTasks: entry.readsInTasks,
            onOpen: () => {
              onAction("/entry-reads");
            },
          }
        : undefined;
  return (
    <Reading
      id={entry.id}
      summary={summary}
      body={entry.body}
      attachments={
        attachment && attachmentHref
          ? [
              {
                name: attachment.name,
                by: attachment.by,
                date: attachment.date,
                onOpen: () => {
                  onAction(attachmentHref);
                },
              },
            ]
          : undefined
      }
      phone={phone}
      byline={{
        approver: approved && {
          ...approved,
          date: displayDate(locale, approved.isoDate ?? approved.date),
        },
        putBack,
        provenance: provenanceRows,
        reviewDate: reviewDateDetail,
        detailsNote: showOwnPartyNote
          ? t("web.library.reading.ownPartyRefusal")
          : undefined,
        defaultProvenanceOpen: provenanceOpen,
        activity: bylineActivity,
        proposer:
          entry.proposed && waiting?.actor
            ? { ...waiting, actor: waiting.actor }
            : undefined,
      }}
      entries={markdown}
      rule={entry.rule && !entry.proposed}
      spaceName={spaceName}
      changeWaiting={showChangeWaiting}
      changeWaitingText={changeWaitingText}
      changeLink={
        changeLink && { label: changeLink.label, href: changeLink.href }
      }
      relayedMarkNotice={relayedMarkNotice}
      flags={flagsSummary}
      fix={fix}
      outgoing={outgoing}
      backlinks={backlinks}
      brokenLinkCount={entry.brokenLinkCount}
      previous={index > 0 ? neighbor(siblings[index - 1]) : undefined}
      next={index >= 0 ? neighbor(siblings[index + 1]) : undefined}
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
