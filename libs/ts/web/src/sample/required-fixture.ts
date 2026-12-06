export function requiredFixture<T>(
  value: T | null | undefined,
  name: string,
): T {
  if (value == null) throw new Error(`Missing fixture for ${name}`);
  return value;
}
