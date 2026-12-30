import { useLocale, useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import { useFormats } from "@lorebay/ui/format";
import {
  markdownLinks,
  resolveMarkdownEntryLink,
} from "@lorebay/ui/markdown-view";
import { type RouteNavigation } from "../../../../shell/route-navigation";
import { Reading } from "@lorebay/ui/reading";
import {
  displayDate,
  entryFlag,
  knowledgeBacklinks,
  knowledgeLinks,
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

export function KnowledgeReading({
  entry,
  hue,
  root,
  all,
  phone,
  activity,
  canFix,
  onEntry,
  onAction,
  onFix,
  waiting,
  baseHref,
  destination,
  attachmentHref,
  asOf,
  spaceName,
  provenanceOpen,
  changeLink,
  versionCount,
}: {
  entry: Entry;
  hue: Folder["hue"];
  root: Folder;
  all: readonly Entry[];
  phone: boolean;
  activity: boolean;
  canFix: boolean;
  onEntry: (id: string) => void;
  onAction: (action: string) => void;
  onFix: (entry: Entry) => void;
  waiting?: Waiting;
  baseHref: string;
  destination: { base: string; navigation: RouteNavigation };
  attachmentHref?: string;
  asOf?: string;
  spaceName?: string;
  provenanceOpen?: boolean;
  changeLink?: ChangeLink;
  versionCount?: number;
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
  const flag = entryFlag({ ...entry, linksTo: outgoing }, asOf);
  const broken =
    entry.brokenLinkCount ?? outgoing.filter(({ entryId }) => !entryId).length;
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
  return (
    <Reading
      id={entry.id}
      hue={hue}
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
        provenance: provenanceFor(t, locale, entry, putBack),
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
      details={
        <>
          {entry.agentReads && (
            <p>
              {t("web.library.reading.readsDetails", {
                reads: format.number(entry.agentReads.reads),
                tasks: format.number(entry.agentReads.tasks),
                days: format.number(entry.agentReads.days),
              })}
            </p>
          )}
          {entry.version !== undefined && (
            <p>
              {t("web.library.reading.viewedVersion", {
                version: format.number(entry.version),
              })}
            </p>
          )}
          {entry.key && (
            <p>
              <bdi>{entry.key}</bdi>
            </p>
          )}
        </>
      }
      entries={markdown}
      rule={entry.rule && !entry.proposed}
      spaceName={spaceName}
      changeWaiting={
        !entry.proposed &&
        (entry.changeWaiting ?? Boolean(entry.waitingChanges))
      }
      changeLink={
        changeLink && { label: changeLink.label, href: changeLink.href }
      }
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
