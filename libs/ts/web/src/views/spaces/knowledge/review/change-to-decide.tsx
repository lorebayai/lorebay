"use client";

import { DiffView } from "@lorebay/ui/diff-view";
import {
  Disclosure,
  DisclosurePanel,
  DisclosureTrigger,
} from "@lorebay/ui/disclosure";
import type { ReactNode } from "react";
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
}: ChangeFacts) {
  const t = useTranslations();
  const lines = [
    goesIn && t("web.knowledge.goesIn", { folder: goesIn }),
    movesTo && t("web.knowledge.movesTo", { folder: movesTo }),
    address && t("web.knowledge.newAddress", { path: address }),
    title && t("web.knowledge.newTitle", { title }),
    summary && (
      <DiffView
        path=""
        title=""
        changes={[{ byline: null, body: summary }]}
        surface="embedded"
        context="full"
        header="legend"
      />
    ),
    rule && t("web.knowledge.ruleMark", { rule }),
    ...effects,
    removes && t("web.knowledge.removes"),
  ].filter(Boolean);
  if (!lines.length) return null;
  return (
    <ul className={css.facts} role="list">
      {lines.map((line, index) => (
        <li key={index}>{line}</li>
      ))}
    </ul>
  );
}

/** One change as a person decides it: everything an approval does stands above Details. */
export function ChangeToDecide({
  heading,
  context,
  notices,
  summary,
  why,
  facts,
  details,
  children,
}: {
  heading?: ReactNode;
  context?: ReactNode;
  notices?: ReactNode;
  summary?: string;
  why?: string;
  facts: ChangeFacts;
  details: ReactNode;
  children?: ReactNode;
}) {
  const t = useTranslations();
  return (
    <div className={css.change}>
      {(heading || context) && (
        <div className={css.head}>
          {heading}
          {context && <p className={css.context}>{context}</p>}
        </div>
      )}
      {notices}
      {summary && <p dir="auto">{summary}</p>}
      {why && <q>{why}</q>}
      <Facts {...facts} />
      {children}
      <Disclosure>
        <DisclosureTrigger>{t("web.knowledge.details")}</DisclosureTrigger>
        <DisclosurePanel>
          <div className={css.details}>{details}</div>
        </DisclosurePanel>
      </Disclosure>
    </div>
  );
}
