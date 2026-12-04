import { AgentMark } from "@lorebay/ui/agent-mark";
import { DiffView } from "@lorebay/ui/diff-view";
import {
  MarkdownView,
  type MarkdownEntryLink,
} from "@lorebay/ui/markdown-view";
import css from "./focused-review.module.css";
import {
  existingRule,
  type ReviewChange,
  type ReviewContext,
} from "./review-model";

export function ruleImpact(
  context: ReviewContext,
  rule: ReviewChange,
  after: string,
) {
  const { ruleLimit } = context;
  if (!ruleLimit || ruleLimit.max <= 0) return undefined;
  const { used, max } = ruleLimit;
  const existing = existingRule(rule, context);
  const additional =
    rule.kind === "move" || rule.kind === "rename"
      ? 0
      : rule.kind === "remove" && existing
        ? -Array.from(existing.body).length
        : Array.from(after).length -
          (existing ? Array.from(rule.before).length : 0);
  const next = Math.max(0, used + additional);
  const format = new Intl.NumberFormat("en-US", { maximumFractionDigits: 2 });
  const percent = (count: number) => `${format.format((count / max) * 100)}%`;
  return {
    text: `Rules limit ${percent(used)} → ${percent(next)}`,
    restriction:
      next > max && additional > 0
        ? `This change needs ${percent(additional)} of the Rules limit. ${percent(Math.max(0, max - used))} is left.`
        : undefined,
  };
}

export function ruleOperation(rule: ReviewChange, context: ReviewContext) {
  if (rule.kind === "remove") return "Remove";
  if (rule.kind === "move") return "Move";
  if (rule.kind === "rename") return "Rename";
  return existingRule(rule, context) ? "Update" : "Add";
}

export type RuleConfirmationSnapshot = {
  proposal: string;
  revision: string;
  claim: string;
  agent: { name: string; harness: string };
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
            changes={[{ byline: null, body: { before: rule.before, after } }]}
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
