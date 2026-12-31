import { Notice } from "@lorebay/ui/notice";
import { TextEnd } from "@lorebay/ui/read-first";
import { ResultReview } from "../../requests/waiting-on-you/review-evidence";
import { useTranslations } from "#translator";
import { useId, useState, type ComponentProps, type ReactNode } from "react";
import {
  ResultVerdictActions,
  type ResultVerdict,
} from "../../requests/waiting-on-you/result-verdict";
import { ResultCard } from "../../requests/waiting-on-you/result-card";
import type { ResultEvidence } from "../../requests/request";
import { Card, CardTitle } from "@lorebay/ui/card";
import { FileListRow, type FileListRowProps } from "@lorebay/ui/file-list-row";
import { PageHeader } from "@lorebay/ui/page-header";
import { Disclosure, DisclosurePanel } from "@lorebay/ui/disclosure";
import { Icon } from "@lorebay/ui/icon";
import { Paper } from "@lorebay/ui/result-reader";
import { Modal } from "@lorebay/ui/space-list";
import { ArrowUpRight, ChevronRight, EyeOff } from "lucide-react";
import type { FileRecord } from "./files-model";
import { resultReadKey } from "../../requests/read-first-keys";
import { unreadResultPart } from "./result-read";
import { acceptWords } from "./model";
import { Pips, TaskLink } from "./frame";
import { PinnedReview } from "./pinned-review";
import { showsTested } from "./review-bar";
import { isUnchecked, TestedRows, uncheckedKey } from "./tested-popover";
import { checkedWords, type TaskView } from "./use-task";
import decisionCss from "./decision.module.css";
import tabsCss from "./tabs.module.css";
import css from "./task-result-review.module.css";

export function renderTaskCheckpoint(view: TaskView) {
  return (checkpoint: string) => {
    const chapter = view.historyLocations?.[checkpoint];
    return chapter !== undefined &&
      view.content.history?.some(({ number }) => number === chapter) ? (
      <CheckpointLink chapter={chapter} onOpen={view.openHistory} />
    ) : undefined;
  };
}

function CheckpointLink({
  chapter,
  onOpen,
}: {
  chapter: number;
  onOpen: (chapter: number) => void;
}) {
  const t = useTranslations();
  return (
    <button
      type="button"
      className={tabsCss.evidence}
      onClick={() => {
        onOpen(chapter);
      }}
    >
      {t("web.tasks.taskPage.checkpointLabel", { chapter })}
    </button>
  );
}

export type TaskResultReviewRecord = {
  /** Stable task ID when available; falls back to `key` if absent. */
  id?: string;
  key: string;
  title: string;
  request: string;
  byline: ReactNode;
  summary?: string;
  tested?: ResultEvidence;
  version: number;
  evidence?: { title: string; href: string };
  files: readonly FileListRowProps[];
  count: string;
  asker: string;
  outcome?: string;
  onVerdict?: (verdict: ResultVerdict, reason?: string) => void;
  canAccept: boolean;
  canRequestChanges: boolean;
};
type TaskReviewActionProps = Omit<
  ComponentProps<typeof ResultVerdictActions>,
  "acceptLabel"
> & {
  version: number;
  named: boolean;
};

export function TaskReviewActions({
  version,
  named,
  ...actions
}: TaskReviewActionProps) {
  const t = useTranslations();
  return (
    <ResultVerdictActions
      {...actions}
      acceptLabel={acceptWords(t, version, named)}
    />
  );
}

type TaskReviewEvidenceProps = {
  view: TaskView;
  onLeave?: () => void;
  inline?: boolean;
};

export function ReviewEvidence(props: TaskReviewEvidenceProps) {
  return <TaskResultReview presentation="task-decision" {...props} />;
}

export function TaskResultReview(
  props:
    | {
        presentation?: "files-record";
        review: TaskResultReviewRecord;
        phone: boolean;
        textKey?: string;
      }
    | ({ presentation: "task-decision" } & TaskReviewEvidenceProps),
) {
  if (props.presentation === "task-decision")
    return <TaskReviewEvidence {...props} />;
  const { review, phone, textKey } = props;
  return (
    <div className={css.review}>
      {!phone && <PageHeader title={review.title} />}
      <Card className={css.reviewCard}>
        <ReviewBody
          phone={phone}
          request={review.request}
          byline={review.byline}
          summary={review.summary}
          tested={review.tested ? { summary: review.tested } : undefined}
          evidence={review.evidence}
          files={{ rows: review.files, count: review.count }}
          outcome={review.outcome}
        />
        {textKey && <TextEnd textKey={textKey} />}
      </Card>
    </div>
  );
}

function TestedLabel({ view }: { view: TaskView }) {
  const t = useTranslations();
  const unchecked = isUnchecked(view);
  return (
    <span className={decisionCss.testedSummary}>
      <span>{t("web.tasks.taskReview.testedLabel")}</span>
      <span className={decisionCss.figure}>
        {!unchecked && <Pips items={view.tested} />}
        <bdi>
          {unchecked
            ? t(uncheckedKey(view))
            : (view.verifiedCount ?? checkedWords(view.tested, t))}
        </bdi>
      </span>
    </span>
  );
}

function CompactTested({
  view,
  onLeave,
}: {
  view: TaskView;
  onLeave?: () => void;
}) {
  const [open, setOpen] = useState(false);
  const [fileId, setFileId] = useState<string>();
  const panelId = useId();
  const file = view.files.find(({ id }) => id === fileId);

  function openEvidence(evidence: FileRecord) {
    if (evidence.document || evidence.tombstone) {
      setFileId(evidence.id);
      return;
    }
    onLeave?.();
    view.openResultFile(evidence);
  }

  return (
    <>
      <Disclosure open={open}>
        <button
          type="button"
          className={decisionCss.evidenceRow}
          aria-expanded={open}
          aria-controls={panelId}
          onClick={() => {
            setOpen(!open);
          }}
        >
          <TestedLabel view={view} />
          <Icon icon={ChevronRight} className={decisionCss.evidenceChevron} />
        </button>
        <DisclosurePanel id={panelId}>
          <TestedRows view={view} onOpenEvidence={openEvidence} />
        </DisclosurePanel>
      </Disclosure>
      {file && (
        <Modal
          phone={view.phone}
          title={file.filename ?? file.title}
          scrollBody
          onClose={() => {
            setFileId(undefined);
          }}
        >
          {file.tombstone ? (
            <p className={decisionCss.evidenceEmpty}>{file.tombstone}</p>
          ) : (
            file.document && (
              <Paper doc={file.document} version={file.version} />
            )
          )}
        </Modal>
      )}
    </>
  );
}

type ReviewTested =
  | { summary: ResultEvidence }
  | { view: TaskView; compact: boolean; onLeave?: () => void };

function ReviewBody({
  phone,
  request,
  byline,
  summary,
  tested,
  evidence,
  files,
  outcome,
}: {
  phone: boolean;
  request?: string;
  byline?: ReactNode;
  summary?: string;
  tested?: ReviewTested;
  evidence?: { title: string; href: string; task?: boolean };
  files?: { rows: readonly FileListRowProps[]; count: string };
  outcome?: string;
}) {
  const t = useTranslations();
  return (
    <>
      {request && <p>{request}</p>}
      {byline}
      {summary && <CardTitle>{summary}</CardTitle>}
      {tested && <ReviewChecks {...tested} />}
      {evidence && (
        <TaskLink
          className={evidence.task ? decisionCss.evidenceRow : undefined}
          href={evidence.href}
        >
          {evidence.task ? (
            <>
              <span>{evidence.title}</span>
              <span />
              <Icon icon={ArrowUpRight} />
            </>
          ) : (
            evidence.title
          )}
        </TaskLink>
      )}
      {files && (
        <>
          <div className={css.reviewHeading}>
            <CardTitle>{t("web.tasks.taskPage.resultFiles")}</CardTitle>
            <p>{files.count}</p>
          </div>
          <ul>
            {files.rows.map((file) => (
              <FileListRow key={file.id} {...file} phone={phone} />
            ))}
          </ul>
        </>
      )}
      {outcome && <p role="status">{outcome}</p>}
    </>
  );
}

function ReviewChecks(props: ReviewTested) {
  const t = useTranslations();
  if ("summary" in props)
    return (
      <ResultCard
        name={t("web.tasks.taskReview.testedLabel")}
        presentation="pips"
        {...props.summary}
      />
    );
  const { view, onLeave } = props;
  if (!showsTested(view)) return null;
  return (
    <>
      {view.tested.length ? (
        <CompactTested view={view} onLeave={onLeave} />
      ) : view.embedded ? (
        <p className={decisionCss.evidenceEmpty}>
          {t("web.tasks.taskReview.testedNoneStated")}
        </p>
      ) : (
        <div className={decisionCss.evidenceRow}>
          {t("web.tasks.taskReview.testedNoneStated")}
        </div>
      )}
    </>
  );
}

/** What the decision rests on: the plan sheet, then what has been tested. */
function TaskReviewEvidence({
  view,
  onLeave,
  inline,
}: {
  view: TaskView;
  onLeave?: () => void;
  inline?: boolean;
}) {
  const t = useTranslations();
  const hiddenIds = new Set(
    view.result?.task.result.deliverables
      .filter(({ hidden }) => hidden.length)
      .map(({ id }) => id),
  );
  const hiddenFiles = view.files.filter(({ id }) => hiddenIds.has(id));
  const full = view.result;
  const readKey =
    view.layout === "sheet"
      ? undefined
      : (unreadResultPart(view)?.key ??
        resultReadKey(view.spaceId, view.scene.id, view.version));
  if (full && !view.embedded) {
    const review = (
      <ResultReview
        label={t("web.tasks.taskReview.deliveredResult")}
        review={full}
        phone={view.phone}
        navigation={view.navigation}
        spaceId={view.spaceId}
        textKey={readKey}
        renderCheckpoint={renderTaskCheckpoint(view)}
      />
    );
    return (
      <>
        {inline ? <PinnedReview>{review}</PinnedReview> : review}
        {hiddenIds.size > 0 && (
          <Notice>
            {t("web.tasks.taskReview.hiddenTextSentence", {
              count: hiddenIds.size,
            })}
          </Notice>
        )}
      </>
    );
  }
  const compact = Boolean(view.embedded && !onLeave);
  return (
    <div
      className={decisionCss.evidence}
      data-inline={(inline && !compact) || undefined}
      data-compact={Boolean(view.embedded) || undefined}
      data-phone={view.phone || undefined}
      data-hidden-text={hiddenFiles.length > 0 || undefined}
    >
      <ReviewBody
        phone={view.phone}
        tested={{ view, compact, onLeave }}
        evidence={
          !view.embedded && view.planSheet && view.planSheetHref
            ? { title: view.planSheet, href: view.planSheetHref, task: true }
            : undefined
        }
      />
      {hiddenFiles.map((file, index) => (
        <button
          type="button"
          className={decisionCss.evidenceRow}
          key={file.id}
          onClick={() => {
            view.openResultFile(file);
            onLeave?.();
          }}
        >
          <span>
            {index === 0 &&
              t("web.tasks.taskReview.hiddenTextPrefix", {
                count: hiddenFiles.length,
              })}
            {file.title} · {file.hiddenRun?.label}
          </span>
          <Icon icon={EyeOff} />
          <Icon icon={ChevronRight} />
        </button>
      ))}
      {readKey && <TextEnd textKey={readKey} />}
    </div>
  );
}
