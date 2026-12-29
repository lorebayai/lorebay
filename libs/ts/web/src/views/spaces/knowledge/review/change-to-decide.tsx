"use client";

import { Button } from "@lorebay/ui/button";
import {
  Dialog,
  DialogBackdrop,
  DialogBody,
  DialogClose,
  DialogContent,
  DialogFooter,
  DialogTitle,
  DialogTrigger,
} from "@lorebay/ui/dialog";
import { DiffView } from "@lorebay/ui/diff-view";
import {
  Disclosure,
  DisclosurePanel,
  DisclosureTrigger,
} from "@lorebay/ui/disclosure";
import { FactList, type Fact } from "@lorebay/ui/fact-list";
import { LtrValue } from "@lorebay/ui/ltr-value";
import type { Translate } from "@lorebay/ui/messages";
import { SheetBand } from "@lorebay/ui/sheet-band";
import { ChevronRight } from "lucide-react";
import { Fragment, type ReactNode } from "react";
import { useTranslations } from "#translator";
import css from "./change-to-decide.module.css";

export type ChangeAct = "new" | "change" | "rule" | "move" | "removal";

/** What an approval does besides changing the text. */
export interface ChangeFacts {
  goesIn?: string;
  movesTo?: string;
  address?: string;
  title?: string;
  summary?: { before: string; after: string };
  rule?: "becomes" | "stops" | "changes";
  effects?: readonly string[];
  removes?: boolean;
  /** The name and address the change replaces. */
  was?: { title?: string; address?: string };
}

export function actText(t: Translate, act: ChangeAct) {
  return t("web.knowledge.act", { act });
}

export function actInText(
  t: Translate,
  act: ChangeAct,
  space: string,
  opts?: { newRule?: boolean; link?: (name: ReactNode) => ReactNode },
) {
  const link = opts?.link ?? ((name: ReactNode) => <bdi>{name}</bdi>);
  if (act === "new" && opts?.newRule) {
    return t.rich("web.knowledge.newRuleIn", { space, link });
  }
  return t.rich("web.knowledge.actIn", { act, space, link });
}

export function ruleRowLabels(t: Translate) {
  return {
    whoReads: t("web.knowledge.whoReads"),
    everyAgent: t("web.knowledge.everyAgent"),
    rulesLimit: t("web.knowledge.rulesLimit"),
    limitChange: (before: string, after: string) =>
      t("web.knowledge.limitChange", { before, after }),
  };
}

export function topLevelText(t: Translate) {
  return t("web.knowledge.topLevel");
}

export function writtenForText(t: Translate, version: number) {
  return t("web.knowledge.writtenFor", { version });
}

export function sheetDetailLabels(t: Translate) {
  return {
    about: t("web.knowledge.about"),
    folder: t("web.knowledge.folder"),
    seeDetails: t("web.knowledge.seeDetails"),
    whyAndDetails: t("web.knowledge.whyAndDetails"),
  };
}

function renderSentence(sentence: ReactNode) {
  return (
    <bdi>
      {typeof sentence !== "string" || /\p{Sentence_Terminal}$/u.test(sentence)
        ? sentence
        : `${sentence}.`}
    </bdi>
  );
}

function SummaryDiff({
  summary,
  className,
}: {
  summary: { before: string; after: string };
  className?: string;
}) {
  return (
    <div className={className}>
      <DiffView
        path=""
        title=""
        changes={[{ byline: null, summary }]}
        surface="embedded"
        context="full"
        header="legend"
      />
    </div>
  );
}

function Facts({
  goesIn,
  movesTo,
  address,
  title,
  summary,
  rule,
  effects = [],
  removes,
  was,
  hideSummary = false,
  separateEffects = false,
}: ChangeFacts & {
  hideSummary?: boolean;
  separateEffects?: boolean;
}) {
  const t = useTranslations();
  if (separateEffects) {
    const rows: Fact[] = [
      ...(goesIn
        ? [
            {
              id: "goesIn",
              label: t("web.knowledge.folder"),
              value: <span dir="auto">{goesIn}</span>,
            },
          ]
        : []),
      ...(movesTo
        ? [
            {
              id: "movesTo",
              label: t("web.knowledge.movesToLabel"),
              value: <span dir="auto">{movesTo}</span>,
            },
          ]
        : []),
      ...(was?.title
        ? [
            {
              id: "oldTitle",
              label: t("web.knowledge.oldTitleLabel"),
              value: <span dir="auto">{was.title}</span>,
            },
          ]
        : []),
      ...(title
        ? [
            {
              id: "newTitle",
              label: t("web.knowledge.newTitleLabel"),
              value: <span dir="auto">{title}</span>,
            },
          ]
        : []),
      ...(was?.address
        ? [
            {
              id: "oldAddress",
              label: t("web.knowledge.oldAddressLabel"),
              value: <LtrValue>{was.address}</LtrValue>,
            },
          ]
        : []),
      ...(address
        ? [
            {
              id: "newAddress",
              label: t("web.knowledge.newAddressLabel"),
              value: <LtrValue>{address}</LtrValue>,
            },
          ]
        : []),
      ...(rule
        ? [
            {
              id: "rule",
              label: t("web.knowledge.ruleLabel"),
              value: t("web.knowledge.ruleMark", { rule }),
            },
          ]
        : []),
      ...(removes
        ? [
            {
              id: "removes",
              label: t("web.knowledge.actionLabel"),
              value: t("web.knowledge.removes"),
            },
          ]
        : []),
    ];
    return (
      <>
        {rows.length > 0 && <FactList variant="sheet" facts={rows} />}
        {effects.length > 0 && (
          <div className={css.factLines}>
            {effects.map((sentence, index) => (
              <p key={index} dir="auto">
                {renderSentence(sentence)}
              </p>
            ))}
          </div>
        )}
        {!hideSummary && summary && <SummaryDiff summary={summary} />}
      </>
    );
  }
  const sentences = [
    goesIn && t("web.knowledge.goesIn", { folder: goesIn }),
    movesTo && t("web.knowledge.movesTo", { folder: movesTo }),
    address &&
      t.rich("web.knowledge.newAddress", {
        path: address,
        value: (path) => <LtrValue>{path}</LtrValue>,
      }),
    rule && t("web.knowledge.ruleMark", { rule }),
    ...effects,
    removes && t("web.knowledge.removes"),
  ].filter(Boolean);
  return (
    <>
      {sentences.length > 0 && (
        <p>
          {sentences.map((sentence, index) => (
            <Fragment key={index}>
              {index > 0 && " "}
              {/* Not every server sentence ends with a full stop. */}
              {renderSentence(sentence)}
            </Fragment>
          ))}
        </p>
      )}
      {title && <p dir="auto">{t("web.knowledge.newTitle", { title })}</p>}
      {was?.title && (
        <p dir="auto">{t("web.knowledge.oldTitle", { title: was.title })}</p>
      )}
      {was?.address && (
        <p>
          {t.rich("web.knowledge.oldAddress", {
            path: was.address,
            value: (path) => <LtrValue>{path}</LtrValue>,
          })}
        </p>
      )}
      {!hideSummary && summary && <SummaryDiff summary={summary} />}
    </>
  );
}

/** A sheet's last row, for what a decision doesn't turn on. */
export function SheetDetails({
  label,
  phone = false,
  phoneLabel,
  backLabel,
  defaultOpen,
  children,
}: {
  label?: string;
  phone?: boolean;
  phoneLabel?: string;
  backLabel?: string;
  defaultOpen?: boolean;
  children?: ReactNode;
}) {
  const t = useTranslations();
  if (!children) return null;
  const triggerLabel = label ?? t("web.knowledge.seeDetails");
  if (phone) {
    const sheetTitle = phoneLabel ?? label ?? t("web.knowledge.whyAndDetails");
    return (
      <Dialog presentation="sheet">
        <DialogTrigger
          render={
            <Button
              variant="ghost"
              size="sm"
              trailingIcon={ChevronRight}
              className={css.phoneDetails}
            />
          }
        >
          {sheetTitle}
        </DialogTrigger>
        <DialogBackdrop />
        <DialogContent layout="divided">
          <DialogTitle>{sheetTitle}</DialogTitle>
          <DialogBody>
            <div className={css.details}>{children}</div>
          </DialogBody>
          <DialogFooter>
            <DialogClose render={<Button variant="secondary" size="touch" />}>
              {backLabel ?? t("web.knowledge.back")}
            </DialogClose>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    );
  }
  return (
    <Disclosure defaultOpen={defaultOpen}>
      <DisclosureTrigger>{triggerLabel}</DisclosureTrigger>
      <DisclosurePanel>
        <div className={css.details}>{children}</div>
      </DisclosurePanel>
    </Disclosure>
  );
}

/** One change as a person decides it: everything an approval does stands above Details. */
export function ChangeToDecide({
  context,
  notices,
  kindLine,
  summary,
  why,
  facts,
  attachments,
  ruleText,
  details,
  detailsOpen,
  sheet,
  end,
  children,
}: {
  context?: ReactNode;
  notices?: ReactNode;
  kindLine?: ReactNode;
  summary?: string;
  why?: string;
  facts: ChangeFacts;
  attachments?: ReactNode;
  /** Sets the reading size for a Rule's text inside the change. */
  ruleText?: boolean;
  details?: ReactNode;
  detailsOpen?: boolean;
  /** Fills a band with what changes, for a decision on its own sheet. */
  sheet?: {
    heading?: ReactNode;
    why?: ReactNode;
    rows?: readonly Fact[];
    underRows?: ReactNode;
    details?: ReactNode;
    /** Omits the outer sunken band when the diff itself draws Now and New blocks. */
    stacked?: boolean;
    /** Uses the neutral sunken surface for the Rule text band. */
    quiet?: boolean;
    /** Moves a new entry's summary into Details as About. */
    hideSummary?: boolean;
    /** Folds the reason and details into a bottom sheet on phones. */
    phone?: boolean;
    disclosureLabel?: string;
    phoneLabel?: string;
  };
  /** Read sentinels that sit after everything the person must read. */
  end?: ReactNode;
  children?: ReactNode;
}) {
  const t = useTranslations();
  const summaryLine = summary && (
    <p dir="auto" className={sheet ? css.summary : undefined}>
      {summary}
    </p>
  );
  const quote = why && <q>{why}</q>;
  const body = ruleText ? (
    <div className={css.ruleText}>{children}</div>
  ) : (
    children
  );
  const bodyContent = (
    <>
      {kindLine && <p className={css.kindLine}>{kindLine}</p>}
      {sheet?.heading}
      {body}
      {!sheet?.hideSummary &&
        (summaryLine ??
          (facts.summary && (
            <SummaryDiff summary={facts.summary} className={css.summaryDiff} />
          )))}
      {attachments}
      <Facts {...facts} hideSummary separateEffects />
      {end}
    </>
  );
  const detailsBody = (details || sheet?.details) && (
    <div className={css.details}>
      {details}
      {sheet?.details}
    </div>
  );
  const phoneSheet = Boolean(
    sheet?.phone && (sheet.why || quote || detailsBody),
  );
  const triggerLabel =
    sheet?.disclosureLabel ??
    (sheet ? t("web.knowledge.seeDetails") : t("web.knowledge.details"));
  const phoneTriggerLabel =
    sheet?.phoneLabel ?? t("web.knowledge.whyAndDetails");
  return (
    <div className={css.change}>
      {context && <p className={css.context}>{context}</p>}
      {notices}
      {sheet ? (
        <>
          {sheet.stacked ? (
            <div className={css.stackedChange}>{bodyContent}</div>
          ) : sheet.quiet ? (
            <div className={css.quietBand}>{bodyContent}</div>
          ) : (
            <SheetBand>{bodyContent}</SheetBand>
          )}
          {!phoneSheet && (
            <>
              {sheet.why}
              {quote}
            </>
          )}
          {sheet.rows && sheet.rows.length > 0 && (
            <FactList variant="sheet" facts={sheet.rows} />
          )}
          {sheet.underRows}
        </>
      ) : (
        <>
          {summaryLine}
          {quote}
          <Facts {...facts} />
          {attachments}
          {body}
          {end}
        </>
      )}
      <SheetDetails
        phone={phoneSheet}
        label={triggerLabel}
        phoneLabel={phoneTriggerLabel}
        backLabel={t("web.knowledge.back")}
        defaultOpen={detailsOpen}
      >
        {phoneSheet ? (
          <>
            {sheet?.why}
            {quote}
            {details}
            {sheet?.details}
          </>
        ) : (
          detailsBody && (
            <>
              {details}
              {sheet?.details}
            </>
          )
        )}
      </SheetDetails>
    </div>
  );
}
