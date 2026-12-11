const units = ["KB", "MB", "GB", "TB"] as const;
const amounts = {
  1: new Intl.NumberFormat("en-US", { maximumFractionDigits: 1 }),
  2: new Intl.NumberFormat("en-US", { maximumFractionDigits: 2 }),
};

function print(gb: number, digits: 1 | 2) {
  let value = Math.max(gb * 1_000_000, 1);
  let unit = 0;
  // An amount that rounds up to 1,000 takes the next unit.
  while (value >= 1_000 - 0.5 / 10 ** digits && unit < units.length - 1) {
    value /= 1_000;
    unit += 1;
  }
  return `${amounts[digits].format(value)} ${units[unit] ?? "TB"}`;
}

/** Prints decimal gigabytes in the unit that keeps them under 1,000, with a second decimal where one would read as a limit they aren't at. */
export function formatStorage(gb: number, limitGb?: number) {
  if (gb <= 0) return "0 GB";
  const text = print(gb, 1);
  return limitGb !== undefined && gb !== limitGb && text === print(limitGb, 1)
    ? print(gb, 2)
    : text;
}

/** The share of a limit that's used, rounded toward what is still true: 99.8% never reads as full, and a little never reads as none. */
export function storageShare(usedGb: number, limitGb: number) {
  if (usedGb <= 0) return "0%";
  const percent = (usedGb / limitGb) * 100;
  if (percent < 1) return "Under 1%";
  // The nudge undoes division error; an amount below the limit must still never read as full.
  const whole = Math.floor(percent + 1e-9);
  return `${String(usedGb < limitGb ? Math.min(whole, 99) : whole)}%`;
}
