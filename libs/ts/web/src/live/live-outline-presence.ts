import {
  OutlineFailure,
  type outlineClient,
  type Person,
} from "./live-outline";

export function outlinePresence(
  read: ReturnType<typeof outlineClient>["people"],
  show: (people: readonly Person[]) => void,
  refuse: () => void,
) {
  let timer: ReturnType<typeof setInterval> | undefined;
  let active: AbortController | undefined;
  let pending = false;

  function clear(): Person[] {
    active?.abort();
    active = undefined;
    pending = false;
    return [];
  }

  async function refresh() {
    if (timer === undefined) return;
    pending = !!active;
    if (active) return;
    const request = new AbortController();
    active = request;
    try {
      const { people } = await read(request.signal);
      request.signal.throwIfAborted();
      show(people);
    } catch (error) {
      if (!request.signal.aborted) {
        if (error instanceof OutlineFailure && error.refused) refuse();
        else show(clear());
      }
    } finally {
      if (active === request) {
        active = undefined;
        if (pending) void refresh();
      }
    }
  }

  return {
    clear,
    refresh,
    watch() {
      if (timer !== undefined) return;
      timer = setInterval(() => void refresh(), 10_000);
      void refresh();
    },
    stop() {
      clearInterval(timer);
      timer = undefined;
      return clear();
    },
  };
}
