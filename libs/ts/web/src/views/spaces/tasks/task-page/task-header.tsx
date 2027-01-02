import { useTranslations } from "#translator";
import { relayProvenance } from "../../../../relay-provenance";
import { Button } from "@lorebay/ui/button";
import { IconButton } from "@lorebay/ui/icon-button";
import { Icon } from "@lorebay/ui/icon";
import { LtrValue } from "@lorebay/ui/ltr-value";
import { Notice } from "@lorebay/ui/notice";
import { OutcomeLine } from "@lorebay/ui/outcome-line";
import { useSidePanelClose } from "@lorebay/ui/side-panel";
import { ArrowLeft, ChevronLeft, X } from "lucide-react";
import { VersionSwitcher } from "./version-switcher";
import { routePath } from "../../../../routes";
import { FrameOfflineNotice } from "../../../../shell/frame-offline-notice";
import { TaskAvailability } from "./edges";
import { Mark, Name, TaskStatus } from "./frame";
import { VerdictName } from "./request-details";
import { showsReviewDock } from "./review-bar";
import { TaskLink } from "./frame";
import { TitleTools } from "./title-tools";
import { isWordsResultReview, ReturnedAgentGuidance } from "./result-page";
import type { TaskView } from "./use-task";
import css from "./page.module.css";

export function StaleResultNotice({
  request,
  version,
  replacement,
  history,
}: {
  request: string;
  version?: number;
  replacement?: { request: string; href?: string };
  history?: readonly { id: string; words: string }[];
}) {
  const t = useTranslations();
  return (
    <>
      <Notice tone="stale" role="status">
        {version === undefined
          ? t.rich("web.tasks.taskPage.staleResult", {
              request: () => <LtrValue>{request}</LtrValue>,
            })
          : t.rich("web.tasks.taskPage.replacedResult", {
              request: () => <LtrValue>{request}</LtrValue>,
              version,
            })}
        {replacement?.href && (
          <>
            {" "}
            {t.rich("web.tasks.taskPage.replacementResultLink", {
              request: () => (
                <TaskLink href={replacement.href}>
                  <LtrValue>{replacement.request}</LtrValue>
                </TaskLink>
              ),
            })}
          </>
        )}
      </Notice>
      {history?.map(({ id, words }) => (
        <Notice key={id}>{words}</Notice>
      ))}
    </>
  );
}

/** The phone toolbar, a sibling of the header so its sticky range spans the page. */
export function PhoneHeaderRow({ view }: { view: TaskView }) {
  const t = useTranslations();
  const closePanel = useSidePanelClose();
  if (!view.phone || view.onCloseFocus) return null;
  const tasksHref = routePath("tasks", {
    namespace: view.namespace,
    space: view.spaceSlug,
  });
  const showTitle = view.layout !== "sheet";
  const backLabel = t("web.tasks.taskPage.backToTasks");
  const backIcon = <Icon icon={ArrowLeft} />;
  return (
    <div className={css.phoneHeaderRow} data-phone-header="">
      {/* In a panel, Back closes it, which keeps the list's filters and focus. */}
      {closePanel ? (
        <button
          type="button"
          className={css.phoneBack}
          aria-label={backLabel}
          onClick={closePanel}
        >
          {backIcon}
        </button>
      ) : (
        <TaskLink
          className={css.phoneBack}
          href={tasksHref}
          aria-label={backLabel}
        >
          {backIcon}
        </TaskLink>
      )}
      {showTitle ? (
        <h1
          className={css.phoneHeaderTitle}
          data-phone-title=""
          data-task-heading=""
          tabIndex={-1}
        >
          {view.scene.title}
        </h1>
      ) : (
        <span className={css.phoneHeaderTitle} />
      )}
      {!view.versionPage?.unavailable && (
        <span className={css.phoneHeaderActions}>
          <TitleTools view={view} phoneHeader />
        </span>
      )}
    </div>
  );
}

export function sameReason(
  container: string | undefined,
  reason: string | undefined,
): boolean {
  const trimmed = reason?.trim();
  if (!trimmed) return false;
  return Boolean(container && container.trim().includes(trimmed));
}

/** Shared standing verdict copy with relay provenance and quote, used in Details. */
export function StandingVerdictLine({ view }: { view: TaskView }) {
  const t = useTranslations();
  const { scene } = view;
  const statusName = scene.statusBy;
  const recordedReason =
    view.verdict || view.verdictReason === scene.verdictRelayQuote
      ? undefined
      : view.verdictReason;

  const relayBy = scene.verdictRelayBy ?? statusName;
  const verdictChannel = scene.verdictChannel;
  if (!statusName || verdictChannel === undefined) return null;
  const provenance = relayProvenance(
    verdictChannel,
    scene.verdictRelayAttribution,
  );
  return (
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
              {recordedReason && !sameReason(scene.why, recordedReason) && (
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
  );
}

/** Slim banner strip shown under PhoneHeaderRow when the desktop Header is suppressed. */
export function PhoneTaskNotices({
  view,
  onRetryVersion,
}: {
  view: TaskView;
  onRetryVersion?: () => void;
}) {
  const t = useTranslations();
  const { scene, versionPage } = view;
  const unavailable = versionPage?.unavailable;
  const wordsReview = isWordsResultReview(view);
  const hasStandingVerdict =
    !wordsReview &&
    Boolean(scene.statusBy) &&
    scene.verdictChannel !== undefined;
  const showConflict =
    !unavailable &&
    !wordsReview &&
    (view.verdictConflict?.kind === "already_decided" ||
      (view.verdictConflict?.kind === "version_changed" &&
        !view.verdictDialog &&
        !view.reviewOpen &&
        !(view.decisionAsk?.kind === "verdict" && view.showDecision)));
  const showVersionError =
    Boolean(versionPage?.error) &&
    versionPage?.loading === undefined &&
    (!view.detailsOpen || unavailable);
  const showAvailability =
    !unavailable &&
    (view.availability === "offline" || view.availability === "read-only");
  const showFrameOffline = !unavailable && view.availability !== "offline";
  return (
    <div className={css.phoneNotices}>
      {!unavailable && hasStandingVerdict && <HeaderTaskStatus view={view} />}
      {unavailable && (
        <div className={css.phoneFactsLine}>
          <VersionSwitcher view={view} />
        </div>
      )}
      {showConflict && view.verdictConflict && (
        <OutcomeLine
          outcome={{
            kind: "refused",
            message:
              view.verdictConflict.kind === "already_decided" &&
              hasStandingVerdict &&
              scene.verdictState
                ? t("web.tasks.taskReview.nothingRecorded")
                : view.verdictConflict.message,
          }}
        />
      )}
      {!unavailable && scene.status !== "returned" && (
        <ReturnContext view={view} />
      )}
      {showVersionError && versionPage?.error && (
        <OutcomeLine
          outcome={{ kind: "failed", message: versionPage.error }}
          onRetry={
            unavailable ? undefined : (onRetryVersion ?? versionPage.onRetry)
          }
        />
      )}
      {showAvailability && (
        <TaskAvailability
          offline={view.availability === "offline"}
          retry={view.onRetry}
        />
      )}
      {showFrameOffline && <FrameOfflineNotice />}
    </div>
  );
}

function ReturnContext({ view }: { view: TaskView }) {
  const { status, verdictTag } = view.scene;
  if (
    view.historyRequest ||
    (status !== "working" && status !== "waiting" && status !== "returned")
  )
    return null;
  const reason =
    view.returnReason ??
    (status === "returned" ? view.verdictReason : undefined);
  const tag =
    view.returnTag ?? (status === "returned" ? verdictTag : undefined);
  return (
    (reason || tag) && (
      <p className={css.returnContext} data-return-context="">
        {tag && <strong>{tag}</strong>}
        {tag && reason && " · "}
        {reason && <q>{reason}</q>}
      </p>
    )
  );
}

function HeaderTaskStatus({
  view,
  hideReturnReason = false,
}: {
  view: TaskView;
  hideReturnReason?: boolean;
}) {
  const t = useTranslations();
  const { scene, phone } = view;
  const statusName = scene.statusBy;
  const recordedReason = view.verdict ? undefined : view.verdictReason;
  const showReason =
    !hideReturnReason &&
    recordedReason &&
    !sameReason(scene.why, recordedReason);
  const notMe = view.takeBackVerdict(scene.standingVerdictId);
  const state = scene.verdictState ?? scene.status;
  const verdict =
    statusName && scene.verdictChannel !== undefined
      ? t.rich("web.tasks.taskReview.answeredLine", {
          state: state === "returned" ? "changes_requested" : (state ?? ""),
          ownParty: scene.verdictOwnParty ? "yes" : "no",
          who: () => <bdi>{statusName}</bdi>,
        })
      : undefined;
  return (
    <TaskStatus
      scopeKey={`${view.selectedChoice ?? String(view.version)}:${scene.standingVerdictId ?? ""}`}
      scene={
        showReason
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
            loading={view.pendingTakeBackVerdictId === scene.standingVerdictId}
          >
            {t("web.tasks.taskReview.notMe")}
          </Button>
        )
      }
      phone={phone}
    />
  );
}

function HeaderStatus({ view }: { view: TaskView }) {
  const t = useTranslations();
  const { scene, phone } = view;
  const wordsReview = isWordsResultReview(view);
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
    !wordsReview &&
    scene.kind === "delivered" &&
    !view.historyRequest &&
    (!hasResultBody || !askQuotesHeadline || inlineDecision);
  const returnShowsReason =
    !view.historyRequest &&
    (scene.status === "working" ||
      scene.status === "waiting" ||
      scene.status === "returned") &&
    Boolean(
      view.returnReason ??
      (scene.status === "returned" ? view.verdictReason : undefined),
    );
  const showStatusLine = !wordsReview;
  return (
    <>
      {showStatusLine && (
        <HeaderTaskStatus view={view} hideReturnReason={returnShowsReason} />
      )}
      <ReturnContext view={view} />
      <ReturnedAgentGuidance view={view} />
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
      {!wordsReview &&
        (view.verdictConflict?.kind === "already_decided" ||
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
                scene.statusBy &&
                scene.verdictChannel !== undefined &&
                scene.verdictState
                  ? t("web.tasks.taskReview.nothingRecorded")
                  : view.verdictConflict.message,
            }}
          />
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
  const wordsReview = isWordsResultReview(view);
  const closeFocusVerdicts =
    phone && view.onCloseFocus && view.supplementVerdicts;
  const Title = level === 1 ? "h1" : "h2";
  const tasksHref = routePath("tasks", {
    namespace: view.namespace,
    space: view.spaceSlug,
  });
  const desktopWordsHeader =
    !phone && level === 1 && wordsReview && !unavailable;
  const inlineStatus = desktopWordsHeader && Boolean(scene.word);
  return (
    <header className={css.header}>
      {desktopWordsHeader && (
        <TaskLink
          className={css.desktopBackLink}
          href={tasksHref}
          aria-label={t("web.tasks.taskPage.backToTasks")}
        >
          <Icon icon={ChevronLeft} />
          <span>{t("web.tasks.taskReview.tasksBackLink")}</span>
        </TaskLink>
      )}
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
        ) : inlineStatus ? (
          <div className={css.titleWithStatus}>
            <Title data-task-heading="" tabIndex={-1}>
              {scene.title}
            </Title>
            <span
              className={css.inlineStatus}
              data-task-status=""
              tabIndex={-1}
            >
              <span
                className={css.inlineStatusDot}
                data-tone={scene.tone}
                aria-hidden="true"
              />
              <span>{scene.word}</span>
            </span>
          </div>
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
