import {
  OutlineFailure,
  type outlineClient,
  type Person,
} from "./live-outline";

type Lookup = "ids" | "members";

export function outlinePresence(
  read: ReturnType<typeof outlineClient>["people"],
  show: (people: readonly Person[]) => void,
  refuse: () => void,
) {
  let timer: ReturnType<typeof setInterval> | undefined;
  let active: AbortController | undefined;
  let pending: Lookup | undefined;
  let resolved: Set<string> | undefined;

  function clear(): Person[] {
    active?.abort();
    active = undefined;
    pending = undefined;
    resolved = undefined;
    people = [];
    return people;
  }

  let people: Person[] = [];
  async function refresh(lookup: Lookup) {
    if (timer === undefined) return;
    if (pending !== "members") pending = lookup;
    if (active) return;
    const request = new AbortController();
    active = request;
    const members = pending === "members" || !resolved;
    pending = undefined;
    try {
      const answer = await read(members, request.signal);
      request.signal.throwIfAborted();
      const present = new Set(answer.people);
      people = (answer.members ?? people).filter(({ id }) => present.has(id));
      if (members) resolved = present;
      else if ([...present].some((id) => !resolved?.has(id)))
        pending = "members";
      for (const id of resolved ?? [])
        if (!present.has(id)) resolved?.delete(id);
      show(people);
    } catch (error) {
      if (!request.signal.aborted) {
        if (error instanceof OutlineFailure && error.refused) refuse();
        else show(clear());
      }
    } finally {
      if (active === request) {
        active = undefined;
        if (pending) void refresh(pending);
      }
    }
  }

  return {
    clear,
    refresh,
    watch() {
      if (timer !== undefined) return;
      timer = setInterval(() => void refresh("ids"), 10_000);
      void refresh("members");
    },
    stop() {
      clearInterval(timer);
      timer = undefined;
      return clear();
    },
  };
}
