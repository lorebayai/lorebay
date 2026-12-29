import { useTranslations } from "#translator";
import { relayProvenance } from "../../../../relay-provenance";
import { Button } from "@lorebay/ui/button";
import { IconButton } from "@lorebay/ui/icon-button";
import { Icon } from "@lorebay/ui/icon";
import { OutcomeLine } from "@lorebay/ui/outcome-line";
import { useSidePanelClose } from "@lorebay/ui/side-panel";
import { ArrowLeft, X } from "lucide-react";
import { VersionSwitcher } from "./version-switcher";
import { routePath } from "../../../../routes";
import { FrameOfflineNotice } from "../../../../shell/frame-offline-notice";
import { TaskAvailability } from "./edges";
import { Mark, Name, TaskStatus } from "./frame";
import { VerdictName } from "./request-details";
import { showsReviewDock } from "./review-bar";
import { TaskLink } from "./frame";
import { TitleTools } from "./title-tools";
import type { TaskView } from "./use-task";
import css from "./page.module.css";

/** The phone toolbar, a sibling of the header so its sticky range spans the page. */
export function PhoneHeaderRow({ view }: { view: TaskView }) {
  const t = useTranslations();
  const closePanel = useSidePanelClose();
  if (!view.phone || view.onCloseFocus) return null;
  const tasksHref = routePath("tasks", {
    namespace: view.namespace,
    space: view.spaceSlug,
  });
  const back = <Icon icon={ArrowLeft} />;
  return (
    <div className={css.phoneHeaderRow} data-phone-header="">
      {/* In a panel, Back closes it, which keeps the list's filters and focus. */}
      {closePanel ? (
        <button
          type="button"
          className={css.phoneBack}
          aria-label={t("web.tasks.taskPage.backToTasks")}
          onClick={closePanel}
        >
          {back}
        </button>
      ) : (
        <TaskLink
          className={css.phoneBack}
          href={tasksHref}
          aria-label={t("web.tasks.taskPage.backToTasks")}
        >
          {back}
        </TaskLink>
      )}
      <h1 className={css.phoneHeaderTitle} data-task-heading="" tabIndex={-1}>
        {view.scene.title}
      </h1>
      {!view.versionPage?.unavailable && (
        <span className={css.phoneHeaderActions}>
          <TitleTools view={view} phoneHeader />
        </span>
      )}
    </div>
  );
}

function HeaderStatus({ view }: { view: TaskView }) {
  const t = useTranslations();
  const { scene, phone } = view;
  const statusName = scene.statusBy;
  const recordedReason = view.verdict ? undefined : view.verdictReason;
  const relayBy = scene.verdictRelayBy ?? statusName;
  const notMe = view.takeBackVerdict(scene.standingVerdictId);
  const verdictChannel = scene.verdictChannel;
  const provenance = relayProvenance(
    verdictChannel,
    scene.verdictRelayAttribution,
  );
  const verdict =
    statusName && verdictChannel !== undefined ? (
      <>
        {scene.verdictState ? (
          <>
            {t.rich("web.tasks.taskReview.standingVerdictLine", {
              state: scene.verdictState,
              version: scene.verdictVersion ?? view.version,
              ownParty: scene.verdictOwnParty ? "yes" : "no",
              declineCode: scene.verdictDeclineCode ?? "",
              hasDuplicateKey: scene.verdictDeclineOfKey ? "yes" : "no",
              duplicateKey: scene.verdictDeclineOfKey ?? "",
              name: statusName,
              date: scene.verdictDate ?? "",
              who: () => (
                <VerdictName name={statusName} channel={verdictChannel} />
              ),
            })}
            {scene.verdictTag && ` · ${scene.verdictTag}`}
            {recordedReason && (
              <>
                {" · "}
                <q>{recordedReason}</q>
              </>
            )}
          </>
        ) : (
          <>
            <VerdictName name={statusName} channel={verdictChannel} />
            {scene.verdictWords || recordedReason !== undefined ? (
              <>
                {" · "}
                {scene.why}
                {recordedReason && (
                  <>
                    {" · "}
                    <q>{recordedReason}</q>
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
        )}
        {provenance && (
          <>
            {" · "}
            {provenance}
          </>
        )}
        {scene.verdictRelayQuote && relayBy && (
          <>
            {" · "}
            {t.rich("web.tasks.taskReview.relayReply", {
              who: relayBy,
              bdi: (chunks) => <bdi>{chunks}</bdi>,
              q: () => <q dir="auto">{scene.verdictRelayQuote}</q>,
            })}
          </>
        )}
      </>
    ) : undefined;
  // A waiting review's bar, card or phone dock may quote the headline; the review dock has no words.
  const askQuotesHeadline =
    !view.receipt &&
    !showsReviewDock(view) &&
    scene.ask?.kind === "verdict" &&
    scene.ask.title === scene.headline;
  const hasResultBody =
    view.documents.length > 0 ||
    view.files.some(({ group }) => group === "review") ||
    Boolean(
      view.content.delivered?.markdown ||
      view.content.delivered?.document ||
      view.content.delivered?.notices?.length,
    );
  const inlineDecision =
    view.decisionAsk?.kind === "verdict" &&
    view.canDecideResult &&
    !view.compareOpen;
  const showHeadline =
    scene.kind === "delivered" &&
    !view.historyRequest &&
    (!hasResultBody || !askQuotesHeadline || inlineDecision);
  const showReturnContext =
    !view.historyRequest &&
    (scene.status === "working" || scene.status === "waiting") &&
    Boolean(view.returnReason || view.returnTag);
  return (
    <>
      <TaskStatus
        scopeKey={`${view.selectedChoice ?? String(view.version)}:${scene.standingVerdictId ?? ""}`}
        scene={
          recordedReason
            ? { ...scene, why: `${scene.why} · ${recordedReason}` }
            : scene
        }
        verdict={verdict}
        action={
          notMe && (
            <Button
              variant="ghost"
              size={view.buttonSize}
              onClick={notMe}
              loading={
                view.pendingTakeBackVerdictId === scene.standingVerdictId
              }
            >
              {t("web.tasks.taskReview.notMe")}
            </Button>
          )
        }
        phone={phone}
      />
      {showHeadline && scene.headline && (
        <p className={css.headline}>
          {!phone && <Mark name={scene.agent} />}
          <span>
            {t.rich("web.tasks.taskPage.agentSaysQuote", {
              agent: () => <Name name={scene.agent} harness={scene.harness} />,
              q: () => <q dir="auto">{scene.headline}</q>,
            })}
          </span>
        </p>
      )}
      {(view.verdictConflict?.kind === "already_decided" ||
        (view.verdictConflict?.kind === "version_changed" &&
          !view.verdictDialog &&
          !view.reviewOpen &&
          !(
            view.decisionAsk?.kind === "verdict" &&
            (!phone || view.showDecision)
          ))) && (
        <OutcomeLine
          outcome={{
            kind: "refused",
            // The standing verdict line above already names the reviewer and the verdict.
            message:
              view.verdictConflict.kind === "already_decided" &&
              verdict &&
              scene.verdictState
                ? t("web.tasks.taskReview.nothingRecorded")
                : view.verdictConflict.message,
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
    </>
  );
}

export function Header({
  view,
  level = 1,
  onRetryVersion,
}: {
  view: TaskView;
  level?: 1 | 2;
  onRetryVersion?: () => void;
}) {
  const t = useTranslations();
  const { scene, phone, versionPage } = view;
  const unavailable = versionPage?.unavailable;
  const closeFocusVerdicts =
    phone && view.onCloseFocus && view.supplementVerdicts;
  const Title = level === 1 ? "h1" : "h2";
  if (phone && !view.onCloseFocus) {
    return (
      <>
        {unavailable && (
          <div className={css.phoneFactsLine}>
            <VersionSwitcher view={view} />
          </div>
        )}
        {versionPage?.error &&
          versionPage.loading === undefined &&
          (!view.detailsOpen || unavailable) && (
            <OutcomeLine
              outcome={{ kind: "failed", message: versionPage.error }}
              onRetry={
                unavailable
                  ? undefined
                  : (onRetryVersion ?? versionPage.onRetry)
              }
            />
          )}
        {!unavailable &&
          (view.availability === "offline" ||
            view.availability === "read-only") && (
            <TaskAvailability
              offline={view.availability === "offline"}
              retry={view.onRetry}
            />
          )}
        {!unavailable && level === 1 && view.availability !== "offline" && (
          <FrameOfflineNotice />
        )}
      </>
    );
  }
  return (
    <header className={css.header}>
      <div className={css.titleRow}>
        {view.onCloseFocus ? (
          <>
            <Title data-task-heading="" tabIndex={-1}>
              {scene.title}
            </Title>
            <IconButton
              icon={X}
              label={t("web.tasks.taskPage.closeAction")}
              size={phone ? "touch" : "md"}
              onClick={view.onCloseFocus}
            />
          </>
        ) : (
          <Title data-task-heading="" tabIndex={-1}>
            {scene.title}
          </Title>
        )}
        {!phone &&
          (unavailable ? (
            <VersionSwitcher view={view} />
          ) : (
            <TitleTools view={view} />
          ))}
      </div>
      {!unavailable && closeFocusVerdicts && <TitleTools view={view} />}
      {phone && !view.onCloseFocus && unavailable && (
        <div className={css.phoneFactsLine}>
          <VersionSwitcher view={view} />
        </div>
      )}
      {!unavailable && <HeaderStatus view={view} />}
      {versionPage?.error &&
        versionPage.loading === undefined &&
        (!view.detailsOpen || unavailable) && (
          <OutcomeLine
            outcome={{ kind: "failed", message: versionPage.error }}
            onRetry={
              unavailable && phone
                ? undefined
                : (onRetryVersion ?? versionPage.onRetry)
            }
          />
        )}
      {!unavailable &&
        (view.availability === "offline" ||
          view.availability === "read-only") && (
          <TaskAvailability
            offline={view.availability === "offline"}
            retry={view.onRetry}
          />
        )}
      {!unavailable && level === 1 && view.availability !== "offline" && (
        <FrameOfflineNotice />
      )}
    </header>
  );
}
