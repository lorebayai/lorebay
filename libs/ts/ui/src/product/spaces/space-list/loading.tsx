import { Skeleton } from "../../../primitives/skeleton";
import { VisuallyHidden } from "../../../primitives/visually-hidden";
import { Header } from "./rows";
import css from "./loading.module.css";

const heading: Record<string, string> = {
  goals: "Goals",
  tasks: "Tasks",
  members: "Members",
  "org-spaces": "All spaces",
  "knowledge-entry": "Knowledge",
};
const rows = [1, 2, 3];

function RowSkeletons({ mark = true }: { mark?: boolean }) {
  return (
    <div className={css.rows}>
      {rows.map((row) => (
        <div className={css.row} key={row}>
          {mark && <Skeleton shape="circle" className={css.mark} />}
          <div className={css.lines}>
            <Skeleton className={css.rowTitle} />
            <Skeleton className={css.byline} />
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
}: {
  page: string;
  release: 0 | 1;
  phone: boolean;
  showTitle?: boolean;
}) {
  const knownTitle = heading[page];
  return (
    <div
      className={css.loading}
      data-phone={phone || undefined}
      role="status"
      aria-busy="true"
    >
      <VisuallyHidden render={showTitle && !knownTitle ? <h1 /> : undefined}>
        {knownTitle
          ? `Loading ${knownTitle.toLowerCase()}…`
          : "Loading the file…"}
      </VisuallyHidden>
      {!showTitle ? null : knownTitle ? (
        <Header
          title={knownTitle}
          detail={
            page === "members" ? <Skeleton className={css.byline} /> : undefined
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
      ) : (
        <RowSkeletons />
      )}
    </div>
  );
}
