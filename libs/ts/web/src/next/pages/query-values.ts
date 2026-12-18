export type Search = Readonly<Record<string, string | string[] | undefined>>;

const wordLimit = 200;
const wordCharacter = /\P{White_Space}/u;
const pagePattern = /^[1-9]\d{0,3}$/;

export function words(value: Search[string]): string | undefined {
  if (typeof value !== "string") return undefined;
  const text = Array.from(value.replaceAll("\0", ""))
    .slice(0, wordLimit)
    .join("");
  return wordCharacter.test(text) ? text : undefined;
}

export function pageNumber(value: Search[string]): number {
  return typeof value === "string" && pagePattern.test(value)
    ? Number(value)
    : 1;
}

export function oneOf<T extends string>(
  value: Search[string],
  of: readonly T[],
): T | undefined {
  return typeof value === "string"
    ? of.find((candidate) => candidate === value)
    : undefined;
}
