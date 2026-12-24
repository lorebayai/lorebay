import { AgentMark } from "@lorebay/ui/agent-mark";
import { DiffView } from "@lorebay/ui/diff-view";
import {
  MarkdownView,
  type MarkdownEntryLink,
} from "@lorebay/ui/markdown-view";
import css from "./focused-review.module.css";
import {
  existingRule,
  summaryRevision,
  type ReviewChange,
  type ReviewContext,
} from "./review-model";

function formatExactPercent(count: number, max: number) {
  const format = new Intl.NumberFormat("en-US", { maximumFractionDigits: 2 });
  return `${format.format((count / max) * 100)}%`;
}

export function ruleImpact(
  context: ReviewContext,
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
        ? `${String(minAfter)}%`
        : `${String(minAfter)}–${String(maxAfter)}%`;
    const needed = Math.ceil(additional / step);
    const leftText =
      share > 100
        ? "0% is left."
        : share === 100
          ? "Less than 1% is left."
          : `${String(100 - share)}% is left.`;
    return {
      text: `Rules limit ${String(share)}% → ${afterLabel}`,
      restriction:
        additional > 0 && minUsed + additional > max
          ? `This change needs ${String(needed)}% of the Rules limit. ${leftText}`
          : undefined,
    };
  }

  const { used } = ruleLimit;
  const next = Math.max(0, used + additional);
  return {
    text: `Rules limit ${formatExactPercent(used, max)} → ${formatExactPercent(next, max)}`,
    restriction:
      next > max && additional > 0
        ? `This change needs ${formatExactPercent(additional, max)} of the Rules limit. ${formatExactPercent(Math.max(0, max - used), max)} is left.`
        : undefined,
  };
}

export function ruleOperation(rule: ReviewChange, context: ReviewContext) {
  const existing = existingRule(rule, context);
  if (rule.kind === "remove" || (rule.rule === false && existing))
    return "Remove";
  if (rule.kind === "move") return "Move";
  if (rule.kind === "rename") return "Rename";
  return existing ? "Update" : "Add";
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
  const operation = ruleOperation(rule, context);
  const space = context.space.name;
  const summary = summaryRevision(rule);
  const consequence = {
    Add: `This adds the Rule to ${space}. Agents read it in full at the start of every session in this space.`,
    Update: `This updates the Rule in ${space}. Agents read the updated wording in full at the start of every session in this space.`,
    Move: `This moves the Rule in ${space}. Agents still read it in full at the start of every session in this space.`,
    Rename: `This renames the Rule in ${space}. Agents still read it in full at the start of every session in this space.`,
    Remove: `This removes the Rule from ${space}. Agents no longer read it at the start of every session in this space.`,
  }[operation];
  return (
    <>
      {snapshot ? (
        <div className={css.ruleWords}>
          <p className={css.meta}>
            Proposal {snapshot.proposal}, revision {snapshot.revision}
          </p>
          <h2>{rule.title}</h2>
          <dl className={css.ruleSnapshot}>
            <div>
              <dt>Before</dt>
              <dd>
                <MarkdownView
                  markdown={rule.before}
                  variant="compact"
                  entries={entries}
                />
              </dd>
            </div>
            <div>
              <dt>After</dt>
              <dd>
                <MarkdownView
                  markdown={after}
                  variant="compact"
                  entries={entries}
                />
              </dd>
            </div>
          </dl>
          <div className={css.ruleClaim}>
            <strong>Agent’s claim</strong>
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
          {impact?.text ?? "Rules limit use is unavailable."}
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
