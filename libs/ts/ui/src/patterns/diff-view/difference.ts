export type DifferenceLine = { mark: string; text: string };

/** Separates the two texts from an ordered difference with two-character line marks. */
export function splitDifference(difference: string) {
  const lines = difference.split("\n");
  if (lines.at(-1) === "") lines.pop();
  const sharedCr = lines.every((line) => line.endsWith("\r"));
  const rows = lines.map((line): DifferenceLine => ({
    mark: line.slice(0, 1),
    text: line.slice(2, sharedCr ? -1 : undefined),
  }));
  const before: string[] = [];
  const after: string[] = [];
  let changed = false;
  for (const { mark, text } of rows) {
    if (mark !== "+") before.push(text);
    if (mark !== "-") after.push(text);
    changed ||= mark === "+" || mark === "-";
  }
  return { before: before.join("\n"), after: after.join("\n"), changed, rows };
}
