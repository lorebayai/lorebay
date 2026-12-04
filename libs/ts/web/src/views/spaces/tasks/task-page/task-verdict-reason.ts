export function isOtherTaskKey(reference: string, current?: string) {
  const key = reference.trim().toUpperCase();
  return /^T-[1-9]\d*$/u.test(key) && key !== current?.toUpperCase();
}

export function validTaskVerdictReason(
  reason: string | undefined,
  key: string,
) {
  const duplicate = reason?.trim().match(/^duplicate of(?:\s+(.*))?$/iu);
  return !duplicate || isOtherTaskKey(duplicate[1] ?? "", key);
}
