import { formats } from "../../../format";
import { englishTranslator } from "../../story-data/translator";
import { world } from "../../story-data/world";
import {
  datedReadingWords,
  leftOutWords,
  measure,
  meetsTarget,
  readingDate,
  readingStateWords,
  targetWords,
  type TargetReading,
  type TargetReadingsProps,
} from "./target-readings";

const englishFormats = formats("en");

type WorldCheck = (typeof world.goals)[number]["checks"][number];
type TargetCheck = Extract<WorldCheck, { target: unknown }>;
type JudgmentCheck = Extract<WorldCheck, { judgment: unknown }>;

const goal = world.goals.find(({ name }) => name === "Crew pricing page");
const checks: readonly WorldCheck[] = goal?.checks ?? [];
const target = checks.find((item): item is TargetCheck => "target" in item);
const judgment = checks.find(
  (item): item is JudgmentCheck => "judgment" in item,
);
if (!goal || !target || !judgment) {
  throw new Error(
    "Target reading examples need a goal with both a measured check and a judgment check.",
  );
}

export const pricingGoal = goal;
export const pricingTarget = target;
export const pricingJudgment = judgment;

type TargetTerms = Omit<TargetReadingsProps, "lines" | "readings">;

const newestFirst = (first: TargetReading, second: TargetReading) =>
  Date.parse(second.at) - Date.parse(first.at);

export function stateLine(
  readings: readonly TargetReading[],
  terms: TargetTerms,
) {
  const setter = readings.find(
    (reading) => reading.setsState && reading.version === terms.version,
  );
  if (setter)
    return readingStateWords(englishTranslator, englishFormats, setter, terms);
  const cleared = readings
    .filter(
      (reading) =>
        reading.setsState &&
        reading.version < terms.version &&
        meetsTarget(reading.value, terms.direction, terms.target),
    )
    .sort(newestFirst)[0];
  return cleared
    ? `passed ${readingDate(englishFormats, cleared.at)} on version ${String(cleared.version)}`
    : `No reading yet · ${targetWords(englishTranslator, englishFormats, terms.direction, terms.target, terms.unit)}`;
}

/** Readings on the current version newer than the one that sets the state. */
export function newerLines(
  readings: readonly TargetReading[],
  terms: TargetTerms,
) {
  const current = readings
    .filter((reading) => reading.version === terms.version)
    .sort(newestFirst);
  const setter = current.findIndex((reading) => reading.setsState);
  return current
    .slice(0, setter === -1 ? 0 : setter)
    .map((reading) =>
      datedReadingWords(englishTranslator, englishFormats, reading),
    );
}

export function targetReadingsExample(
  readings: readonly TargetReading[],
  terms: Partial<TargetTerms> & { name?: string } = {},
): TargetReadingsProps {
  const props: TargetTerms = {
    version: pricingTarget.target.version,
    target: pricingTarget.target.target,
    baseline: pricingTarget.target.baseline,
    unit: pricingTarget.target.unit,
    direction: pricingTarget.target.direction,
    ...terms,
  };
  const name = terms.name ?? pricingTarget.text;
  const versions = [...new Set(readings.map(({ version }) => version))].sort(
    (first, second) => second - first,
  );
  return {
    ...props,
    name: `${pricingTarget.key} ${name}`,
    readings,
    lines: [
      `${pricingGoal.key} ${pricingTarget.key} ${name} · ${targetWords(englishTranslator, englishFormats, props.direction, props.target, props.unit)} · baseline ${measure(englishTranslator, englishFormats, props.baseline, props.unit)}`,
      stateLine(readings, props),
      ...versions.flatMap((version) => [
        ...(version === props.version ? [] : [`Version ${String(version)}`]),
        ...readings
          .filter((reading) => reading.version === version)
          .sort(newestFirst)
          .map((reading) =>
            datedReadingWords(englishTranslator, englishFormats, reading),
          ),
      ]),
      ...(props.readingsLeftOut
        ? [leftOutWords(englishTranslator, props.readingsLeftOut)]
        : []),
    ],
  };
}
