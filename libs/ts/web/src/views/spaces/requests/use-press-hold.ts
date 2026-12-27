import { useLayoutEffect, useRef } from "react";

import { useWebSettings } from "../../../shell/web-settings";

/** Says whether a press came too soon after `key` appeared to be meant for it. */
export function usePressHold(key: string) {
  const { decisionPressDelayMs } = useWebSettings().forms;
  const shownAt = useRef(0);
  useLayoutEffect(() => {
    shownAt.current = performance.now();
  }, [key]);
  // A second press meant for the last request must not decide this one; keys can't double up so.
  return (pointer?: boolean) =>
    pointer === true &&
    performance.now() - shownAt.current < decisionPressDelayMs;
}
