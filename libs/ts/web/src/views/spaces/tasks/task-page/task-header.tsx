import { IconButton } from "@lorebay/ui/icon-button";
import { OutcomeLine } from "@lorebay/ui/outcome-line";
import { X } from "lucide-react";
import { useRef } from "react";
import { TaskAvailability } from "./edges";
import { Mark, Name, Named, TaskStatus } from "./frame";
import { VerdictName } from "./request-details";
import { isResultPage, showsReviewBar } from "./review-bar";
import { ChecksSummary } from "./tested-popover";
import { TitleTools, VersionSelect } from "./title-tools";
import type { TaskView } from "./use-task";
import css from "./page.module.css";

export function Header({ view, level = 1 }: { view: TaskView; level?: 1 | 2 }) {
  const { scene, phone, versionPage } = view;
  const header = useRef<HTMLElement>(null);
  const closeFocusVerdicts =
    phone && view.onCloseFocus && view.supplementVerdicts;
  const Title = level === 1 ? "h1" : "h2";
  const statusName = scene.statusBy;
  const recordedReason = view.verdict ? undefined : view.verdictReason;
  const first = statusName?.split(" ")[0];
  const leadingName = scene.why.startsWith("You,")
    ? "You"
    : statusName &&
        (scene.why.startsWith(`${statusName},`) ||
          scene.why.startsWith(`${statusName} `))
      ? statusName
      : first && scene.why.startsWith(`${first},`)
        ? first
        : undefined;
  const verdict =
    scene.verdictChannel && statusName ? (
      <>
        <VerdictName
          name={statusName}
          label={leadingName}
          channel={scene.verdictChannel}
          version={view.version}
          onNotMe={view.canTakeBackVerdict ? view.takeBackVerdict : undefined}
        />
        {leadingName ? (
          <>
            <Named>{scene.why.slice(leadingName.length)}</Named>
            {recordedReason && (
              <>
                {" "}
                · <q>{recordedReason}</q>
              </>
            )}
          </>
        ) : scene.verdictWords || recordedReason !== undefined ? (
          <>
            {" "}
            · <Named>{scene.why}</Named>
            {recordedReason && (
              <>
                {" "}
                · <q>{recordedReason}</q>
              </>
            )}
          </>
        ) : (
          <>
            {" "}
            <q>{scene.why}</q>
          </>
        )}
      </>
    ) : undefined;
  const showReturnContext =
    !view.historyRequest &&
    (scene.word === "Working" || scene.word.startsWith("Waiting")) &&
    Boolean(view.returnReason || view.returnTag);
  return (
    <header ref={header} className={css.header}>
      <div className={css.titleRow}>
        {phone && !view.onCloseFocus && <TitleTools view={view} />}
        {view.onCloseFocus ? (
          <>
            <Title>{scene.title}</Title>
            <IconButton icon={X} label="Close" onClick={view.onCloseFocus} />
          </>
        ) : (
          <Title data-clamp={(phone && isResultPage(view)) || undefined}>
            {scene.title}
          </Title>
        )}
        {!phone && <TitleTools view={view} />}
      </div>
      {closeFocusVerdicts && <TitleTools view={view} />}
      {phone && isResultPage(view) && (
        <div className={css.phoneFactsLine}>
          <span className={css.phoneAgent}>
            <Mark name={scene.agent} />
            <Name name={scene.agent} />
          </span>
          <VersionSelect view={view} />
          <ChecksSummary view={view} />
        </div>
      )}
      <TaskStatus
        scopeKey={view.selectedChoice ?? String(view.version)}
        scene={
          recordedReason
            ? { ...scene, why: `${scene.why} · ${recordedReason}` }
            : scene
        }
        verdict={verdict}
        phone={phone}
      />
      {!phone &&
        isResultPage(view) &&
        !view.historyRequest &&
        !showsReviewBar(view) && (
          <div className={css.checksLine}>
            <ChecksSummary view={view} />
          </div>
        )}
      {(view.verdictConflict?.kind === "already_decided" ||
        (view.verdictConflict?.kind === "version_changed" &&
          !view.verdictDialog &&
          !(
            view.decisionAsk?.kind === "verdict" &&
            (!phone || view.showDecision)
          ))) && (
        <OutcomeLine
          outcome={{
            kind: "refused",
            message: view.verdictConflict.message,
          }}
        />
      )}
      {showReturnContext && (
        <p className={css.returnContext} data-return-context="">
          {view.returnTag && <strong>{view.returnTag}</strong>}
          {view.returnTag && view.returnReason && " · "}
          {view.returnReason && <q>{view.returnReason}</q>}
        </p>
      )}
      {versionPage?.error && versionPage.loading === undefined && (
        <OutcomeLine
          outcome={{ kind: "failed", message: versionPage.error }}
          onRetry={() => {
            header.current
              ?.querySelector<HTMLElement>(
                "[data-result-version], [data-task-status]",
              )
              ?.focus({ preventScroll: true });
            versionPage.onRetry();
          }}
        />
      )}
      {(view.availability === "offline" ||
        view.availability === "read-only") && (
        <TaskAvailability
          offline={view.availability === "offline"}
          retry={view.onRetry}
        />
      )}
    </header>
  );
}
