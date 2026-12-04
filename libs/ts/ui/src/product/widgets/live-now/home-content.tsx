import { Figure } from "@lorebay/ui/figure";

import {
  Agent,
  Count,
  Empty,
  Rows,
  inScope,
  sizeLimit,
  type WidgetContentProps,
  type WidgetRequest,
} from "@lorebay/ui/widget-content";
export type LiveReading = {
  key: string;
  title: string;
  spaceId: string;
  agent: string;
  headline?: string;
  age: string;
  sponsor?: string;
  viewers: readonly string[];
  chapters?: number;
  tasks: readonly { key: string; title: string }[];
  reportedAt: number;
  startedAt?: number;
  requestId?: string;
  href: string;
};

export function HomeLiveNow({
  size,
  phone,
  preview,
  scope,
  waiting,
  fullList,
  onOpen,
  data,
  contributors,
  order,
  filters,
}: WidgetContentProps & {
  data: {
    live: readonly LiveReading[];
    galleryRequests: readonly WidgetRequest[];
  };
}) {
  const waitingIds = new Map(
    (preview ? data.galleryRequests : (waiting ?? [])).map((request) => [
      request.id,
      request,
    ]),
  );
  const items = data.live
    .filter(
      (run) =>
        inScope(scope, run.spaceId) &&
        (!filters?.agent || run.agent === filters.agent) &&
        (!filters?.goal || run.title === filters.goal),
    )
    .sort(
      (a, b) =>
        Number(Boolean(b.requestId && waitingIds.has(b.requestId))) -
          Number(Boolean(a.requestId && waitingIds.has(a.requestId))) ||
        (order === "oldest"
          ? (a.startedAt ?? a.reportedAt) - (b.startedAt ?? b.reportedAt)
          : b.reportedAt - a.reportedAt),
    );
  if (!items.length)
    return (
      <Empty
        name="Live now"
        message="Live views appear here while agents are working."
      />
    );
  return (
    <>
      <Figure name="Live views running">
        <Count value={items.length} label="running now" />
      </Figure>
      <Rows
        rows={items
          .slice(
            0,
            fullList ? undefined : phone || preview ? 1 : sizeLimit[size],
          )
          .map((run) => ({
            id: run.key,
            title: run.title,
            note: (
              <>
                <Agent name={run.agent} contributors={contributors} />
                {fullList && <span> · {run.headline}</span>}
              </>
            ),
            mark:
              run.requestId && waitingIds.has(run.requestId)
                ? "Waiting on you"
                : run.age,
            open: () => {
              onOpen(
                run.title,
                [
                  run.headline
                    ? `${run.headline} · ${run.age} ago`
                    : `${run.age} ago`,
                  run.sponsor && `${run.agent} · Sponsor ${run.sponsor}`,
                  run.chapters && `${String(run.chapters)} chapters`,
                  run.tasks.length &&
                    run.tasks.map(({ title }) => title).join(", "),
                  run.viewers.length && `${run.viewers.join(", ")} looking`,
                ]
                  .filter(Boolean)
                  .join(" · "),
                run.href,
              );
            },
          }))}
        preview={preview}
      />
    </>
  );
}
