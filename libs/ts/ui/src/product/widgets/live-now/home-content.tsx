import { useTranslations } from "#translator";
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
import { useFormats } from "../../../format";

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

export function liveHomeRows(
  rows: readonly LiveReading[],
  { scope, filters }: Pick<WidgetContentProps, "scope" | "filters">,
) {
  return rows.filter(
    (run) =>
      inScope(scope, run.spaceId) &&
      (!filters?.agent || run.agent === filters.agent) &&
      (!filters?.goal || run.title === filters.goal),
  );
}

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
  const t = useTranslations();
  const format = useFormats();
  const waitingIds = new Map(
    (preview ? data.galleryRequests : (waiting ?? [])).map((request) => [
      request.id,
      request,
    ]),
  );
  const items = liveHomeRows(data.live, { scope, filters }).sort(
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
        name={t("ui.homeOnlyWidgets.liveNow.title")}
        message={t("ui.homeOnlyWidgets.liveNow.emptyHome")}
      />
    );
  return (
    <>
      <Figure name={t("ui.homeOnlyWidgets.liveNow.liveViewsRunning")}>
        <Count
          value={format.number(items.length)}
          label={t("ui.homeOnlyWidgets.liveNow.runningNow")}
        />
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
                {fullList && run.headline && (
                  <span>
                    {t.rich("ui.homeOnlyWidgets.liveNow.headlineNote", {
                      headline: run.headline,
                      bdi: (chunks) => <bdi>{chunks}</bdi>,
                    })}
                  </span>
                )}
              </>
            ),
            mark:
              run.requestId && waitingIds.has(run.requestId)
                ? t("ui.homeOnlyWidgets.liveNow.waitingOnYou")
                : run.age,
            open: () => {
              const ageAgo = t("ui.homeOnlyWidgets.liveNow.ageAgo", {
                age: run.age,
              });
              const parts = [
                run.headline
                  ? format.list([`\u2068${run.headline}\u2069`, ageAgo], "dot")
                  : ageAgo,
                run.sponsor
                  ? t("ui.homeOnlyWidgets.liveNow.agentSponsor", {
                      agent: `\u2068${run.agent}\u2069`,
                      sponsor: `\u2068${run.sponsor}\u2069`,
                    })
                  : "",
                run.chapters
                  ? t("ui.homeOnlyWidgets.liveNow.chaptersCount", {
                      count: run.chapters,
                    })
                  : "",
                run.tasks.length
                  ? format.list(
                      run.tasks.map(({ title }) => `\u2068${title}\u2069`),
                      "comma",
                    )
                  : "",
                run.viewers.length
                  ? t("ui.homeOnlyWidgets.liveNow.viewersLooking", {
                      names: format.list(
                        run.viewers.map((name) => `\u2068${name}\u2069`),
                        "comma",
                      ),
                    })
                  : "",
              ].filter(Boolean);
              onOpen(run.title, format.list(parts, "dot"), run.href);
            },
          }))}
        preview={preview}
      />
    </>
  );
}
