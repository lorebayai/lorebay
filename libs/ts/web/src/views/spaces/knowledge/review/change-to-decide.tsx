"use client";

import { DiffView } from "@lorebay/ui/diff-view";
import {
  Disclosure,
  DisclosurePanel,
  DisclosureTrigger,
} from "@lorebay/ui/disclosure";
import { LtrValue } from "@lorebay/ui/ltr-value";
import type { Translate } from "@lorebay/ui/messages";
import { SheetBand } from "@lorebay/ui/sheet-band";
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

export function topLevelText(t: Translate) {
  return t("web.knowledge.topLevel");
}

export function writtenForText(t: Translate, version: number) {
  return t("web.knowledge.writtenFor", { version });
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
}: ChangeFacts) {
  const t = useTranslations();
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
              <bdi>
                {typeof sentence !== "string" ||
                /\p{Sentence_Terminal}$/u.test(sentence)
                  ? sentence
                  : `${sentence}.`}
              </bdi>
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
      {summary && (
        <DiffView
          path=""
          title=""
          changes={[{ byline: null, body: summary }]}
          surface="embedded"
          context="full"
          header="legend"
        />
      )}
    </>
  );
}

/** One change as a person decides it: everything an approval does stands above Details. */
export function ChangeToDecide({
  context,
  notices,
  summary,
  why,
  facts,
  details,
  detailsOpen,
  sheet,
  children,
}: {
  context?: ReactNode;
  notices?: ReactNode;
  summary?: string;
  why?: string;
  facts: ChangeFacts;
  details?: ReactNode;
  detailsOpen?: boolean;
  /** Fills a band with what changes, for a decision on its own sheet. */
  sheet?: { heading?: ReactNode; why?: ReactNode; details?: ReactNode };
  children?: ReactNode;
}) {
  const t = useTranslations();
  const summaryLine = summary && <p dir="auto">{summary}</p>;
  const quote = why && <q>{why}</q>;
  return (
    <div className={css.change}>
      {context && <p className={css.context}>{context}</p>}
      {notices}
      {sheet ? (
        <>
          <SheetBand>
            {sheet.heading}
            {summaryLine}
            <Facts {...facts} />
            {children}
          </SheetBand>
          {sheet.why}
          {quote}
        </>
      ) : (
        <>
          {summaryLine}
          {quote}
          <Facts {...facts} />
          {children}
        </>
      )}
      {(details || sheet?.details) && (
        <Disclosure defaultOpen={detailsOpen}>
          <DisclosureTrigger>{t("web.knowledge.details")}</DisclosureTrigger>
          <DisclosurePanel>
            <div className={css.details}>
              {details}
              {sheet?.details}
            </div>
          </DisclosurePanel>
        </Disclosure>
      )}
    </div>
  );
}
