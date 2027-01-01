import { hasUnspacedScript } from "@lorebay/ui/format";

const shortNameLimit = 40;
const trailingPunctuation = /[.!?,;:。！？、，；：]+$/u;
const graphemes = new Intl.Segmenter(undefined, { granularity: "grapheme" });

export function deriveGoalShortName(outcome: string): string {
  const text = outcome.trim().replace(/\s+/gu, " ");
  const sentence = text.split(/[.!?](?=\s|$)|[。！？]/u, 1)[0] ?? "";
  const name = sentence.trimEnd().replace(trailingPunctuation, "") || text;
  let count = 0;
  let prefix = name;
  for (const { index } of graphemes.segment(name)) {
    if (++count <= shortNameLimit) continue;
    prefix = name.slice(0, index);
    break;
  }
  if (prefix === name) return name;
  const words =
    hasUnspacedScript(name) || /^\s/u.test(name.slice(prefix.length))
      ? prefix
      : prefix.replace(/\s+\S*$/u, "");
  return words.trimEnd().replace(trailingPunctuation, "") || prefix;
}

const defaultGoalDueDays = 28;

export function defaultGoalDue(today: string): string {
  const date = new Date(`${today}T00:00:00Z`);
  date.setUTCDate(date.getUTCDate() + defaultGoalDueDays);
  return date.toISOString().slice(0, 10);
}
