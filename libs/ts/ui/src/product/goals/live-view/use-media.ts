import { useSyncExternalStore } from "react";

export function useMedia(media: string): boolean {
  return useSyncExternalStore(
    (notify) => {
      const query = window.matchMedia(media);
      query.addEventListener("change", notify);
      return () => {
        query.removeEventListener("change", notify);
      };
    },
    () => window.matchMedia(media).matches,
    () => false,
  );
}
