/** Copies a value and rejects if the browser lacks clipboard access. */
export function copyText(value: string): Promise<void> {
  return Promise.resolve().then(() => navigator.clipboard.writeText(value));
}
