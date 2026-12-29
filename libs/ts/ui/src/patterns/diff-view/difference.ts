/** Separates the two texts from an ordered difference with two-character line marks. */
export function splitDifference(difference: string) {
  const rows = difference.split("\n");
  if (rows.at(-1) === "") rows.pop();
  const before: string[] = [];
  const after: string[] = [];
  let changed = false;
  for (const row of rows) {
    const mark = row[0];
    const text = row.slice(2);
    if (mark !== "+") before.push(text);
    if (mark !== "-") after.push(text);
    changed ||= mark === "+" || mark === "-";
  }
  return { before: before.join("\n"), after: after.join("\n"), changed };
}
