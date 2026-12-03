import { useCallback, useSyncExternalStore } from "react";

export const minute = 60_000;

export function useElapsedMinutes(lastChangedAt: number | undefined) {
  const getMinutes = useCallback(
    () =>
      lastChangedAt === undefined
        ? 0
        : Math.max(0, Math.floor((Date.now() - lastChangedAt) / minute)),
    [lastChangedAt],
  );
  const subscribe = useCallback(
    (update: () => void) => {
      if (lastChangedAt === undefined) return () => undefined;

      let timer: ReturnType<typeof setTimeout>;
      const schedule = () => {
        const nextMinute = lastChangedAt + (getMinutes() + 1) * minute;
        timer = setTimeout(
          () => {
            update();
            schedule();
          },
          Math.min(2_147_483_647, Math.max(1, nextMinute - Date.now())),
        );
      };
      schedule();
      return () => {
        clearTimeout(timer);
      };
    },
    [getMinutes, lastChangedAt],
  );
  return useSyncExternalStore(subscribe, getMinutes, () => 0);
}
