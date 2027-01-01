"use client";

import { useTranslations } from "#translator";
import { AgentMark } from "@lorebay/ui/agent-mark";
import { DiffView } from "@lorebay/ui/diff-view";
import type { Formats } from "@lorebay/ui/format";
import {
  MarkdownView,
  type MarkdownEntryLink,
} from "@lorebay/ui/markdown-view";
import type { Translate } from "@lorebay/ui/messages";
import css from "./focused-review.module.css";
import {
  existingRule,
  summaryRevision,
  type ReviewChange,
  type ReviewContext,
} from "./review-model";

function formatExactPercent(format: Formats, count: number, max: number) {
  return format.number(count / max, {
    style: "percent",
    maximumFractionDigits: 2,
  });
}

export function ruleImpact(
  t: Translate,
  format: Formats,
  context: Pick<ReviewContext, "entries" | "ruleLimit">,
  rule: ReviewChange,
  after: string,
) {
  const { ruleLimit } = context;
  if (!ruleLimit || ruleLimit.max <= 0) return undefined;
  const { max } = ruleLimit;
  const existing = existingRule(rule, context);
  const current = context.entries.find(
    (entry) => entry.id === rule.entryId && !entry.proposed && !entry.removed,
  );
  const existingChars = existing ? Array.from(existing.body).length : 0;
  const proposedBody =
    after !== rule.after
      ? after
      : (rule.body ??
        (rule.kind === "edit" || rule.kind === "rule"
          ? (current?.body ?? after)
          : after));
  const demoting = rule.rule === false && Boolean(existing);
  const additional =
    demoting || (rule.kind === "remove" && existing)
      ? -existingChars
      : rule.kind === "move" || rule.kind === "rename"
        ? 0
        : rule.kind === "remove"
          ? 0
          : Array.from(proposedBody).length - existingChars;

  if ("share" in ruleLimit) {
    // Core reports only usage.share = ceil(characters / step), leaving exact usage in ((share - 1) * step, share * step].
    const step = max / 100;
    const share = Math.max(0, Math.round(ruleLimit.share));
    const maxUsed = share * step;
    const rawMin = share > 0 ? (share - 1) * step + 1 : 0;
    const minUsed = Math.min(maxUsed, Math.max(existingChars, rawMin));
    const afterPercent = (chars: number) =>
      Math.ceil(Math.max(0, chars) / step);
    const minAfter = afterPercent(minUsed + additional);
    const maxAfter = afterPercent(maxUsed + additional);
    const afterLabel =
      minAfter === maxAfter
        ? format.percent(minAfter / 100)
        : t("web.knowledgeReview.ruleConfirmation.range", {
            min: format.percent(minAfter / 100),
            max: format.percent(maxAfter / 100),
          });
    const needed = Math.ceil(additional / step);
    const leftKind = share > 100 ? "zero" : share === 100 ? "underOne" : "some";
    const beforeLabel = format.percent(share / 100);
    return {
      beforeLabel,
      afterLabel,
      share: maxAfter / 100,
      text: t("web.knowledgeReview.ruleConfirmation.impactTextFormatted", {
        before: beforeLabel,
        after: afterLabel,
      }),
      restriction:
        additional > 0 && minUsed + additional > max
          ? t("web.knowledgeReview.ruleConfirmation.restriction", {
              needed: format.percent(needed / 100),
              leftKind,
              zero: format.percent(0),
              one: format.percent(0.01),
              left: format.percent(Math.max(0, 100 - share) / 100),
            })
          : undefined,
    };
  }

  const { used } = ruleLimit;
  const next = Math.max(0, used + additional);
  const beforeLabel = formatExactPercent(format, used, max);
  const afterLabel = formatExactPercent(format, next, max);
  return {
    beforeLabel,
    afterLabel,
    share: next / max,
    text: t("web.knowledgeReview.ruleConfirmation.impactTextFormatted", {
      before: beforeLabel,
      after: afterLabel,
    }),
    restriction:
      next > max && additional > 0
        ? t("web.knowledgeReview.ruleConfirmation.restriction", {
            needed: formatExactPercent(format, additional, max),
            leftKind: "some",
            zero: format.percent(0),
            one: format.percent(0.01),
            left: formatExactPercent(format, Math.max(0, max - used), max),
          })
        : undefined,
  };
}

export type RuleOperation = "add" | "update" | "move" | "rename" | "remove";

export function ruleOperation(
  rule: ReviewChange,
  context: ReviewContext,
): RuleOperation {
  const existing = existingRule(rule, context);
  if (rule.kind === "remove" || (rule.rule === false && existing))
    return "remove";
  if (rule.kind === "move") return "move";
  if (rule.kind === "rename") return "rename";
  return existing ? "update" : "add";
}

export type RuleConfirmationSnapshot = {
  proposal: string;
  revision: string;
  claim: string;
  agent: { name: string; harness?: string };
};

export function RuleConfirmation({
  rule,
  after,
  context,
  impact,
  entries,
  snapshot,
}: {
  rule: ReviewChange;
  after: string;
  context: ReviewContext;
  impact: ReturnType<typeof ruleImpact>;
  snapshot?: RuleConfirmationSnapshot;
  entries: Readonly<Record<string, MarkdownEntryLink>>;
}) {
  const t = useTranslations();
  const operation = ruleOperation(rule, context);
  const space = context.space.name;
  const summary = summaryRevision(rule);
  const consequence = t.rich(
    "web.knowledgeReview.ruleConfirmation.consequence",
    {
      operation,
      space,
      value: (name) => <bdi>{name}</bdi>,
    },
  );
  return (
    <>
      {snapshot ? (
        <div className={css.ruleWords}>
          <p className={css.meta}>
            {t("web.knowledgeReview.ruleConfirmation.snapshotMeta", {
              proposal: snapshot.proposal,
              revision: snapshot.revision,
            })}
          </p>
          <h2>{rule.title}</h2>
          <dl className={css.ruleSnapshot}>
            <div>
              <dt>{t("web.knowledgeReview.ruleConfirmation.before")}</dt>
              <dd>
                <MarkdownView
                  markdown={rule.before}
                  variant="review"
                  entries={entries}
                />
              </dd>
            </div>
            <div>
              <dt>{t("web.knowledgeReview.ruleConfirmation.after")}</dt>
              <dd>
                <MarkdownView
                  markdown={after}
                  variant="review"
                  entries={entries}
                />
              </dd>
            </div>
          </dl>
          <div className={css.ruleClaim}>
            <strong>
              {t("web.knowledgeReview.ruleConfirmation.agentClaim")}
            </strong>
            <AgentMark {...snapshot.agent} />
            <p>{snapshot.claim}</p>
          </div>
        </div>
      ) : (
        <div className={css.ruleWords}>
          <DiffView
            path=""
            title=""
            changes={[
              {
                byline: null,
                body: { before: rule.before, after },
                ...(summary ? { summary } : {}),
              },
            ]}
            entries={entries}
            surface="embedded"
            context="full"
            header="legend"
            headingLevel={2}
          />
        </div>
      )}
      <div className={css.consequence}>
        <p>{consequence}</p>
        <p className={css.meta}>
          {impact?.text ??
            t("web.knowledgeReview.ruleConfirmation.unavailable")}
        </p>
        {impact?.restriction && (
          <p className={css.outcome} role="status">
            {impact.restriction}
          </p>
        )}
      </div>
    </>
  );
}
