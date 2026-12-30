import { useTranslations } from "#translator";
import { Delayed } from "../../../primitives/delayed";
import { Skeleton } from "../../../primitives/skeleton";
import { VisuallyHidden } from "../../../primitives/visually-hidden";
import { SpaceLedger } from "../space-card";
import { Header } from "./rows";
import css from "./loading.module.css";

const headingKeys = {
  goals: "ui.spaces.loading.goals",
  tasks: "ui.spaces.loading.tasks",
  members: "ui.spaces.loading.members",
  "org-spaces": "ui.spaces.loading.orgSpaces",
  "knowledge-entry": "ui.spaces.loading.knowledgeEntry",
} as const;
const loadingKeys = {
  goals: "ui.spaces.loading.loadingGoals",
  tasks: "ui.spaces.loading.loadingTasks",
  members: "ui.spaces.loading.loadingMembers",
  "org-spaces": "ui.spaces.loading.loadingOrgSpaces",
  "knowledge-entry": "ui.spaces.loading.loadingKnowledgeEntry",
} as const;
const rows = [1, 2, 3];

function RowSkeletons({
  mark = true,
  role = false,
}: {
  mark?: boolean;
  role?: boolean;
}) {
  return (
    <div className={css.rows}>
      {rows.map((row) => (
        <div className={css.row} key={row}>
          {mark && <Skeleton shape="circle" className={css.mark} />}
          <div className={css.lines}>
            <Skeleton className={css.rowTitle} />
            <Skeleton className={css.byline} />
            {role && <Skeleton className={css.role} />}
          </div>
        </div>
      ))}
    </div>
  );
}

function ReadingSkeletons() {
  return (
    <div className={css.paper}>
      <Skeleton className={css.title} />
      <Skeleton className={css.byline} />
      <div className={css.paragraph}>
        <Skeleton />
        <Skeleton />
        <Skeleton className={css.lastLine} />
      </div>
      <div className={css.paragraph}>
        <Skeleton />
        <Skeleton className={css.lastLine} />
      </div>
    </div>
  );
}

export function SpacePageLoading({
  page,
  release,
  phone,
  showTitle = true,
  hideTitleVisually = false,
  headingLevel = 1,
  column = "wide",
}: {
  page: string;
  release: 0 | 1;
  phone: boolean;
  showTitle?: boolean;
  hideTitleVisually?: boolean;
  headingLevel?: 1 | 2;
  column?: "wide" | "library";
}) {
  const t = useTranslations();
  const knownHeadingKey = Object.hasOwn(headingKeys, page)
    ? headingKeys[page as keyof typeof headingKeys]
    : undefined;
  const knownLoadingKey = Object.hasOwn(loadingKeys, page)
    ? loadingKeys[page as keyof typeof loadingKeys]
    : undefined;
  const knownTitle = knownHeadingKey ? t(knownHeadingKey) : undefined;
  return (
    <div
      className={css.loading}
      data-page={page}
      data-inline={!showTitle || undefined}
      data-page-column={
        showTitle && page === "knowledge-entry" ? column : undefined
      }
      data-phone={phone || undefined}
      role="status"
      aria-busy="true"
    >
      <VisuallyHidden
        render={
          showTitle && !knownTitle ? (
            headingLevel === 2 ? (
              <h2 />
            ) : (
              <h1 />
            )
          ) : undefined
        }
      >
        {knownLoadingKey
          ? t(knownLoadingKey)
          : t("ui.spaces.loading.loadingFile")}
      </VisuallyHidden>
      {!showTitle ? null : hideTitleVisually && knownTitle ? (
        <VisuallyHidden render={headingLevel === 2 ? <h2 /> : <h1 />}>
          {knownTitle}
        </VisuallyHidden>
      ) : knownTitle ? (
        <Header
          title={knownTitle}
          headingLevel={headingLevel}
          actions={
            page === "org-spaces" && !phone ? (
              <Skeleton shape="block" className={css.create} />
            ) : undefined
          }
          detail={
            page === "members" ? <div className={css.facts} /> : undefined
          }
        />
      ) : (
        <div className={css.fileTitle}>
          <Skeleton className={css.byline} />
          <Skeleton className={css.title} />
          <Skeleton className={css.byline} />
        </div>
      )}
      {page === "knowledge-entry" ? (
        <div className={css.knowledge}>
          <div className={css.folderSpine}>
            <RowSkeletons mark={false} />
          </div>
          <RowSkeletons mark={false} />
          <ReadingSkeletons />
        </div>
      ) : page === "file-view" ? (
        <div className={css.file}>
          <ReadingSkeletons />
          {!phone && <RowSkeletons mark={false} />}
        </div>
      ) : page === "org-spaces" && release === 1 ? (
        <div className={css.cards}>
          {rows.map((row) => (
            <div className={css.card} key={row}>
              <div className={css.cardTitle}>
                <Skeleton shape="circle" className={css.mark} />
                <Skeleton className={css.rowTitle} />
              </div>
              <Skeleton className={css.byline} />
              <Skeleton className={css.lastLine} />
            </div>
          ))}
        </div>
      ) : page === "org-spaces" ? (
        <SpaceLedger
          spaces={[]}
          portfolio={[]}
          loading
          showOverview
          showFilters={false}
          showPeopleFaces={false}
          showGoals={false}
          title={t("ui.spaces.loading.yourSpaces")}
          onOpen={() => {}}
        />
      ) : page === "goals" || page === "tasks" ? (
        <div className={css.recordList}>
          <div className={css.groups}>
            <RowSkeletons />
            <RowSkeletons />
          </div>
          {(release === 1 || page === "tasks") && (
            <div className={css.recordPreview}>
              <ReadingSkeletons />
            </div>
          )}
        </div>
      ) : page === "members" ? (
        <Delayed className={css.members}>
          <div className={css.tools}>
            <Skeleton shape="block" className={css.search} />
            <Skeleton shape="block" className={css.filters} />
          </div>
          <RowSkeletons role />
        </Delayed>
      ) : (
        <RowSkeletons />
      )}
    </div>
  );
}
