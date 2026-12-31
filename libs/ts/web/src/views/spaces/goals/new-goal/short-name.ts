const shortNameLimit = 40;
const trailingPunctuation = /[.!?,;:。！？、，；：]+$/u;

export function deriveGoalShortName(outcome: string): string {
  const text = outcome.trim().replace(/\s+/gu, " ");
  const sentence = text.split(/[.!?](?=\s|$)|[。！？]/u, 1)[0] ?? "";
  const name = sentence.trimEnd().replace(trailingPunctuation, "") || text;
  const characters = Array.from(name);
  if (characters.length <= shortNameLimit) return name;
  const prefix = characters.slice(0, shortNameLimit).join("");
  const words = /\s/u.test(characters[shortNameLimit] ?? "")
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
