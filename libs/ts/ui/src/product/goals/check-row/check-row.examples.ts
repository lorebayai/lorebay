import { formats } from "../../../format";
import { englishTranslator } from "../../story-data/translator";
import { agent, space, world } from "../../story-data/world";
import { measure, targetWords } from "../target-readings";
import {
  newerLines,
  pricingGoal,
  pricingJudgment,
  pricingTarget,
  stateLine,
  targetReadingsExample,
} from "../target-readings/target-readings.examples";
import type { CheckRowProps } from "./check-row";

const tones = { 1: "tint-1", 2: "tint-2", 3: "tint-3" } as const;
const englishFormats = formats("en");
const terms = pricingTarget.target;
const firstName = (name: string) => name.split(" ")[0] ?? name;

export const targetRow = {
  checkKey: pricingTarget.key,
  wording: `${pricingTarget.text} · ${targetWords(englishTranslator, englishFormats, terms.direction, terms.target, terms.unit)} · baseline ${measure(englishTranslator, englishFormats, terms.baseline, terms.unit)}`,
  state: pricingTarget.state,
  status: stateLine(terms.readings, terms),
  beside: newerLines(terms.readings, terms),
  metadata: `${pricingTarget.by} · ${pricingTarget.when}`,
  proof: pricingTarget.proof,
  finding: {
    kind: "note",
    text: "Median of ten loads in the page load trace.",
    evidence: { label: "page-load-trace.json", href: "#page-load-trace" },
  },
  kind: { type: "target", readings: targetReadingsExample(terms.readings) },
} satisfies Omit<CheckRowProps, "onCheck">;

const decider = firstName(pricingJudgment.judgment.decider);
const evidence = pricingJudgment.judgment.evidence.map(
  ({ by, ready }) => `${by} says ${ready ? "it's ready" : "it isn't ready"}`,
);
const quill = agent("quill");

export const judgmentRow = {
  checkKey: pricingJudgment.key,
  wording: pricingJudgment.text,
  state: pricingJudgment.state,
  status: `${decider} decides · not decided yet`,
  beside: evidence,
  metadata: "",
  proof: pricingJudgment.proof,
  finding: {
    kind: "agent",
    agent: { name: quill?.name ?? "Quill", tone: tones[quill?.tint ?? 1] },
    text: "The draft matches the new rules on every plan.",
    label: "says it's ready",
  },
  kind: { type: "judgment", decider },
} satisfies Omit<CheckRowProps, "onCheck">;

const owner = firstName(pricingGoal.owner);
const today = world.today.replace(/^\S+ /, "");

export const standInJudgmentRow = {
  ...judgmentRow,
  state: "passed",
  status: `${owner} decided it's ready · ${today}`,
  finding: {
    kind: "note",
    text: "The copy matches the new rules on every plan.",
  },
  kind: {
    type: "judgment",
    decider: owner,
    inPlaceOf: {
      name: decider,
      reason: `${decider} left ${space(pricingGoal.space)?.name ?? pricingGoal.space}`,
    },
  },
} satisfies Omit<CheckRowProps, "onCheck">;
