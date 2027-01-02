import type { Request } from "../../views/spaces/requests/request";
import type {
  HomeAgent,
  HomeChange,
  HomeContributor,
} from "../../views/home/home-page/model";
import type {
  HomeSecondaryData,
  ResultCard,
} from "../../views/home/home-page/secondary";
import { homeWidgets, type HomeSource } from "../../widgets";
import type { HomeAnswers } from "./home-data";

export type HomeReads = {
  queue: Request[];
  waitingTotal?: number;
  agents: HomeAgent[];
  contributors: Record<string, HomeContributor>;
  changes: HomeChange[];
  widgets: HomeSecondaryData;
  storage?: HomeAnswers["storage"];
};

/** Every source this server serves. */
export function homeSources(released: ReadonlySet<string>): Set<HomeSource> {
  return new Set(
    Object.values(homeWidgets).flatMap(({ source, surface }) =>
      source && released.has(surface) ? [source] : [],
    ),
  );
}

/** The sources Home's widgets and heading draw from, given the widgets' saved codes. */
export function neededSources(
  codes: readonly string[],
  viewer: boolean,
  released: ReadonlySet<string>,
): Set<HomeSource> {
  const needed = new Set<HomeSource>([viewer ? "seen" : "waiting"]);
  for (const code of codes) {
    const source = homeWidgets[code]?.source;
    if (source) needed.add(source);
  }
  // Done lately stands in when nothing waits; agents surface failed work above the cards.
  needed.add("done");
  needed.add("agents");
  // An agent links to the request it waits on.
  if (codes.some((code) => homeWidgets[code]?.view === "agents"))
    needed.add("waiting");
  const served = homeSources(released);
  return new Set([...needed].filter((source) => served.has(source)));
}

/** Puts the answers that are here onto Home's data. */
export function joinHome(
  empty: HomeSecondaryData,
  {
    waiting,
    seen,
    feed,
    agents,
    results,
    done,
    storage,
  }: Omit<Partial<HomeAnswers>, "results"> & {
    results?: readonly ResultCard[];
  },
): HomeReads {
  const queue = waiting?.queue ?? [];
  return {
    queue,
    waitingTotal: waiting?.total,
    agents: (agents?.agents ?? []).map((agent) => ({
      ...agent,
      requestId:
        agent.state === "Waiting" ? waiting?.asked[agent.id] : undefined,
    })),
    contributors: agents?.contributors ?? {},
    changes: seen ?? [],
    storage,
    widgets: {
      ...empty,
      galleryRequests: queue,
      knowledge: { ...empty.knowledge, batches: waiting?.batches ?? [] },
      feed: feed ?? [],
      tools: agents?.tools ?? [],
      latestResults: results ?? [],
      done: done ? { ...empty.done, weeks: done } : empty.done,
    },
  };
}
