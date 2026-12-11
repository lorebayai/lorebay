import { useEffectEvent, useLayoutEffect, useRef } from "react";

/** Reports a code typed before the page's script ran, from the `code` field inside the returned ref. */
export function useEarlyCode(onTyped: (code: string) => void) {
  const container = useRef<HTMLDivElement>(null);
  const report = useEffectEvent(() => {
    const typed =
      container.current?.querySelector<HTMLInputElement>(
        'input[name="code"]',
      )?.value;
    if (typed) onTyped(typed);
  });
  // The next render writes the state's value over the field, so report before that.
  useLayoutEffect(() => {
    report();
  }, []);
  return container;
}
