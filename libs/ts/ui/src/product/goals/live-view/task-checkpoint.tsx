import { useTranslations } from "#translator";
import { ChevronRight, Circle, Link2Off } from "lucide-react";
import type { ReactNode } from "react";
import { Icon } from "../../../icon";
import { Link } from "../../../primitives/link";
import {
  FileThumbnail,
  type FileThumbnailPreview,
} from "../../files/file-thumbnail";
import css from "./task-checkpoint.module.css";

export interface ShelfFile {
  id: string;
  title: string;
  draft?: boolean;
  cantOpenNotice?: string;
  preview: FileThumbnailPreview;
}

export function LatestFilesShelf({
  files,
  supporting,
  empty,
  proposal,
  outline,
  onOpen,
  onFile,
  onProposal,
  fileAction,
  proposalAction,
}: {
  files: readonly ShelfFile[];
  supporting: number;
  empty: ReactNode;
  proposal?: { title: string; target: string };
  outline?: boolean;
  onOpen: () => void;
  onFile: (id: string) => void;
  onProposal: () => void;
  fileAction?: (file: ShelfFile) => ReactNode;
  proposalAction?: ReactNode;
}) {
  const t = useTranslations();
  const proposalButton = proposal && (
    <button className={css.proposal} type="button" onClick={onProposal}>
      <Icon icon={Circle} />
      <span>
        <strong>{proposal.title}</strong>
        <small>{proposal.target}</small>
      </span>
      <Icon icon={ChevronRight} />
    </button>
  );
  return (
    <section
      className={css.shelf}
      data-outline-shelf={outline || undefined}
      aria-label={t("ui.goalLive.taskCheckpoint.latestFiles")}
    >
      <div className={css.head}>
        <h2>{t("ui.goalLive.taskCheckpoint.latestFiles")}</h2>
        {files.length + supporting > 0 && (
          <Link
            className={css.shelfAction}
            variant="inline"
            render={<button type="button" />}
            onClick={onOpen}
          >
            {t("ui.goalLive.taskCheckpoint.allFiles")}{" "}
            <Icon icon={ChevronRight} />
          </Link>
        )}
      </div>
      {files.length ? (
        <div
          className={css.papers}
          data-with-actions={fileAction ? "" : undefined}
        >
          {files.slice(0, 3).map((file) => {
            const action = fileAction?.(file);
            const card = (
              <button
                type="button"
                className={css.paper}
                key={file.id}
                data-draft={file.draft || undefined}
                data-row={action ? "" : undefined}
                onClick={() => {
                  onFile(file.id);
                }}
              >
                <FileThumbnail preview={file.preview} draft={file.draft} />
                {action ? (
                  <span className={css.paperWords}>
                    <strong>{file.title}</strong>
                    {file.draft && (
                      <span>{t("ui.goalLive.taskCheckpoint.draft")}</span>
                    )}
                    {file.cantOpenNotice && (
                      <span className={css.cantOpen}>
                        <Link2Off size={12} aria-hidden="true" />
                        <span>{file.cantOpenNotice}</span>
                      </span>
                    )}
                  </span>
                ) : (
                  <>
                    <strong>{file.title}</strong>
                    {file.draft && (
                      <span>{t("ui.goalLive.taskCheckpoint.draft")}</span>
                    )}
                    {file.cantOpenNotice && (
                      <span className={css.cantOpen}>
                        <Link2Off size={12} aria-hidden="true" />
                        <span>{file.cantOpenNotice}</span>
                      </span>
                    )}
                  </>
                )}
              </button>
            );
            return action ? (
              <div className={css.actionRow} key={file.id}>
                {card}
                {action}
              </div>
            ) : (
              card
            );
          })}
        </div>
      ) : supporting === 0 ? (
        <p>{empty}</p>
      ) : null}
      {supporting > 0 && (
        <Link
          className={css.shelfAction}
          variant="inline"
          render={<button type="button" />}
          onClick={onOpen}
        >
          {t("ui.goalLive.taskCheckpoint.supporting", { count: supporting })}{" "}
          <Icon icon={ChevronRight} />
        </Link>
      )}
      {proposalButton &&
        (proposalAction ? (
          <div className={css.actionRow}>
            {proposalButton}
            {proposalAction}
          </div>
        ) : (
          proposalButton
        ))}
    </section>
  );
}

export function ChildTaskStrip({
  title,
  headline,
  status,
  onOpen,
}: {
  title: string;
  headline: string;
  status: string;
  onOpen: () => void;
}) {
  return (
    <button
      type="button"
      data-child-strip=""
      className={css.child}
      onClick={onOpen}
    >
      <span>
        <strong>{title}</strong>
        <small>{headline}</small>
      </span>
      <span>{status}</span>
    </button>
  );
}

export function TaskSteps({ done, total }: { done: number; total: number }) {
  const t = useTranslations();
  return (
    <span className={css.stepFigure}>
      {total > 0 && total <= 100 && (
        <span className={css.stepTicks} aria-hidden="true">
          {Array.from({ length: total }, (_, index) => (
            <i key={index} data-done={index < done || undefined} />
          ))}
        </span>
      )}
      <span>{t("ui.goalLive.taskCheckpoint.steps", { done, total })}</span>
    </span>
  );
}
