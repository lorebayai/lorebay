import { personFirstName } from "@lorebay/ui/person-initials";
import { useTranslations } from "#translator";
import { ManualCopy } from "@lorebay/ui/manual-copy";
import { copyText } from "../../../../shell/copy-text";
import { OverlayPresence } from "../../../../shell/overlay-presence";
import { Button } from "@lorebay/ui/button";
import {
  commentCount,
  commentLauncher,
  commentsName,
} from "../../comments/comments-panel";
import { IconButton } from "@lorebay/ui/icon-button";
import { Menu, MenuContent, MenuItem, MenuTrigger } from "@lorebay/ui/menu";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import { Ellipsis, MessageSquare } from "lucide-react";
import { useRef, useState } from "react";
import {
  AskSponsorDialog,
  StopPromptDialog,
  TaskPromptDialog,
} from "./decision-dialogs";
import { OfferAnnouncement, OfferDialog, OfferMenuItem } from "./offer-dialog";
import { AddFileMenuItem } from "./add-file";
import { isWordsResultReview } from "./result-page";
import { isResultPage } from "./review-bar";
import type { TaskView } from "./use-task";
import { resultChoices } from "./version-switcher";
import css from "./frame.module.css";

export function TitleTools({
  view,
  phoneHeader = false,
}: {
  view: TaskView;
  phoneHeader?: boolean;
}) {
  const t = useTranslations();
  const { scene } = view;
  const verdictOnly = view.phone && Boolean(view.onCloseFocus);
  const [action, setAction] = useState<{ taskId: string; sponsor: boolean }>();
  const [promptOpen, setPromptOpen] = useState(false);
  const [sent, setSent] = useState(false);
  const [copied, setCopied] = useState(false);
  const [manual, setManual] = useState<{ link: string; value: string }>();
  const [manualAttempt, setManualAttempt] = useState(0);
  const menu = useRef<HTMLButtonElement>(null);
  const sponsorName = personFirstName(scene.sponsor);
  const link = verdictOnly ? undefined : (view.shortLink ?? view.taskHref);
  const canCancelTask = !verdictOnly && view.canCancelTask;
  const offer = view.offer;
  const canOffer = !verdictOnly && view.canAct ? offer?.mode : undefined;
  const choices = resultChoices(view, t);
  const compareDocs = view.documents.filter((doc) => !doc.singleVersion);
  const canCompareInMenu =
    isResultPage(view) &&
    choices.length > 1 &&
    compareDocs.length > 0 &&
    !view.compareOpen;
  const wordsReview = isWordsResultReview(view);
  const acceptedWordsReview =
    wordsReview &&
    (view.verdict === "accepted" ||
      (view.decidedNow && scene.status === "accepted"));
  const canAddFile = wordsReview && Boolean(view.adding?.onChoose);
  const showReviewMenu =
    (!wordsReview || (acceptedWordsReview && view.supplementVerdicts)) &&
    (view.supplementVerdicts ||
      (view.canDecideResult &&
        !view.historyRequest &&
        scene.status !== "accepted"));
  const promptAsk =
    !verdictOnly &&
    view.decisionAsk?.kind === "prompt" &&
    view.decisionAsk.prompt
      ? view.decisionAsk
      : undefined;
  const showTools =
    !view.historyRequest &&
    Boolean(
      view.phone ||
      (!phoneHeader && !verdictOnly && Boolean(view.resultComments)) ||
      (phoneHeader && view.resultComments) ||
      link ||
      promptAsk ||
      canAddFile ||
      canCancelTask ||
      canOffer ||
      showReviewMenu ||
      choices.length > 1 ||
      canCompareInMenu,
    );
  const stop =
    showTools &&
    view.canAct &&
    view.isWorking &&
    link &&
    action?.taskId === scene.id &&
    action.sponsor === view.isSponsor
      ? {
          phone: view.phone,
          agent: scene.agent,
          sponsor: scene.sponsor,
          sponsorName,
          isSponsor: view.isSponsor,
          text: t("web.tasks.taskPage.finishThenStopPrompt", {
            key: scene.key,
            link,
          }),
        }
      : undefined;
  if (action && !stop) setAction(undefined);
  const closeAction = () => {
    setAction(undefined);
  };
  const tools = showTools && (
    <span
      className={css.tools}
      data-phone={view.phone || undefined}
      data-result-comments={
        (!phoneHeader && Boolean(view.resultComments)) || undefined
      }
    >
      {!phoneHeader &&
        view.resultComments &&
        !verdictOnly &&
        (wordsReview ? (
          (() => {
            const count = commentCount(view.resultComments);
            return (
              <Button
                variant="ghost"
                size="sm"
                leadingIcon={MessageSquare}
                data-words-comments-button=""
                aria-haspopup="dialog"
                aria-label={
                  count && count > 0
                    ? `${commentsName(t)} ${String(count)}`
                    : commentsName(t)
                }
                onClick={view.openResultComments}
              >
                {count && count > 0 ? count : undefined}
              </Button>
            );
          })()
        ) : (
          <Button
            variant="ghost"
            size={view.phone ? "touch" : "md"}
            className={css.commentLauncher}
            leadingIcon={MessageSquare}
            aria-controls={
              view.tab === "result" ? view.resultCommentsHeading : undefined
            }
            onClick={view.openResultComments}
          >
            {commentLauncher(t, view.resultComments, " ")}
          </Button>
        ))}
      {(view.phone ||
        link ||
        promptAsk ||
        canAddFile ||
        canOffer ||
        canCancelTask ||
        showReviewMenu ||
        choices.length > 1 ||
        canCompareInMenu ||
        (phoneHeader && view.resultComments)) && (
        <Menu presentation={view.phone ? "sheet" : "popover"}>
          <MenuTrigger
            render={
              <IconButton
                ref={menu}
                icon={Ellipsis}
                label={t("web.tasks.taskPage.moreForTask", {
                  title: scene.title,
                })}
                size={view.phone ? "touch" : "md"}
                data-task-menu=""
                data-cancel-task={canCancelTask || undefined}
              />
            }
          />
          <MenuContent aria-label={t("web.tasks.taskPage.taskActionsLabel")}>
            {view.phone && view.resultComments && (
              <MenuItem
                onSelect={() => {
                  view.openResultComments();
                }}
              >
                {commentLauncher(t, view.resultComments, " ")}
              </MenuItem>
            )}
            {wordsReview && view.adding?.onChoose && (
              <AddFileMenuItem onChoose={view.adding.onChoose} />
            )}
            {showReviewMenu && (
              <>
                <MenuItem
                  onSelect={() => {
                    view.openReview();
                  }}
                >
                  {t("web.tasks.taskReview.reviewAct")}
                </MenuItem>
                {view.supplementVerdicts &&
                  view.canAccept &&
                  scene.status !== "accepted" &&
                  (scene.status === "returned" ||
                    (!view.decisionAsk &&
                      (view.scene.kind === "result" ||
                        (view.scene.kind === "delivered" &&
                          (scene.status === "to review" ||
                            Boolean(scene.noReviewerReason) ||
                            scene.status === "waiting"))))) && (
                    <MenuItem
                      onSelect={() => {
                        view.showVerdictDialog("accepted");
                      }}
                    >
                      {t("web.tasks.taskReview.acceptResultEllipsis")}
                    </MenuItem>
                  )}
                {scene.status !== "returned" && view.canRequestChanges && (
                  <MenuItem
                    onSelect={() => {
                      view.openReview("changes");
                    }}
                  >
                    {t("web.tasks.taskReview.requestChangesEllipsis")}
                  </MenuItem>
                )}
                <MenuItem
                  onSelect={() => {
                    view.openReview("declined");
                  }}
                >
                  {t("web.tasks.taskReview.declineEllipsis")}
                </MenuItem>
              </>
            )}
            {view.canAct &&
              view.isWorking &&
              link &&
              (view.isSponsor || view.onAskSponsor) && (
                <MenuItem
                  onSelect={() => {
                    setSent(false);
                    setAction({ taskId: scene.id, sponsor: view.isSponsor });
                  }}
                >
                  {view.isSponsor
                    ? t("web.tasks.taskPage.stopPromptMenu", {
                        agent: scene.agent,
                      })
                    : t("web.tasks.taskPage.askSponsorToStopMenu", {
                        sponsor: sponsorName,
                        agent: scene.agent,
                      })}
                </MenuItem>
              )}
            {canOffer && offer && (
              <OfferMenuItem
                onSelect={() => {
                  offer.open(canOffer);
                }}
              />
            )}
            {promptAsk && (
              <MenuItem
                onSelect={() => {
                  setPromptOpen(true);
                }}
              >
                {t("web.tasks.taskPage.showPrompt")}
              </MenuItem>
            )}
            {canCancelTask && (
              <MenuItem
                onSelect={() => {
                  view.setMode("cancel");
                }}
              >
                {t("web.tasks.taskPage.cancelTaskEllipsis")}
              </MenuItem>
            )}
            {choices.length > 1 && (
              <MenuItem
                onSelect={() => {
                  view.openEarlierVersions();
                }}
              >
                {t("web.tasks.taskPage.earlierVersionsTitle")}
              </MenuItem>
            )}
            {canCompareInMenu && (
              <MenuItem
                onSelect={() => {
                  view.openCompare();
                }}
              >
                {t("web.tasks.taskPage.compareAction")}
              </MenuItem>
            )}
            {link && (
              <MenuItem
                onSelect={() => {
                  const url = new URL(link, document.baseURI).href;
                  void copyText(url).then(
                    () => {
                      setCopied(true);
                      setManual(undefined);
                    },
                    () => {
                      setCopied(false);
                      setManualAttempt((attempt) => attempt + 1);
                      setManual({ link, value: url });
                    },
                  );
                }}
              >
                {t("web.tasks.taskPage.copyTaskLink")}
              </MenuItem>
            )}
            {view.phone && (
              <MenuItem
                onSelect={() => {
                  view.setDetailsOpen(true);
                }}
              >
                {t("web.tasks.taskPage.detailsTab")}
              </MenuItem>
            )}
          </MenuContent>
        </Menu>
      )}
      <VisuallyHidden role="status">
        {sent
          ? t("web.tasks.taskPage.questionSentTo", { sponsor: scene.sponsor })
          : copied
            ? t("web.tasks.taskPage.taskLinkCopied")
            : ""}
      </VisuallyHidden>
    </span>
  );
  return (
    <>
      {tools}
      {offer && !verdictOnly && (
        <>
          <OfferAnnouncement name={offer.sentTo} />
          <OverlayPresence selection={offer.draft}>
            {(draft, lifecycle) => (
              <OfferDialog
                draft={draft}
                lifecycle={lifecycle}
                controls={offer}
                phone={view.phone}
                task={{
                  key: scene.key,
                  id: scene.id,
                  space: scene.spaceId,
                  agent: scene.agent,
                }}
                finalFocus={() => menu.current}
              />
            )}
          </OverlayPresence>
        </>
      )}
      {manual && manual.link === link && (
        <ManualCopy
          key={manualAttempt}
          value={manual.value}
          label={t("web.tasks.taskPage.taskLinkCopyFallback")}
        />
      )}
      <OverlayPresence
        selection={
          promptOpen && promptAsk?.prompt
            ? {
                title: promptAsk.title,
                hint:
                  promptAsk.prompt.hint ||
                  (scene.agent
                    ? t("web.tasks.taskPage.pasteInNamedAgentChat", {
                        agent: scene.agent,
                      })
                    : t("web.tasks.taskPage.pasteInAgentChat")),
                text: promptAsk.prompt.text,
                copyLabel: t("web.tasks.taskReview.copyPromptShort"),
              }
            : undefined
        }
      >
        {(shown, lifecycle) => (
          <TaskPromptDialog
            lifecycle={lifecycle}
            phone={view.phone}
            title={shown.title}
            hint={shown.hint}
            text={shown.text}
            copyLabel={shown.copyLabel}
            onClose={() => {
              setPromptOpen(false);
            }}
            finalFocus={() => menu.current}
          />
        )}
      </OverlayPresence>
      <OverlayPresence selection={stop}>
        {(shown, lifecycle) =>
          shown.isSponsor ? (
            <StopPromptDialog
              lifecycle={lifecycle}
              phone={shown.phone}
              agent={shown.agent}
              text={shown.text}
              onClose={closeAction}
              finalFocus={() => menu.current}
            />
          ) : (
            <AskSponsorDialog
              lifecycle={lifecycle}
              phone={shown.phone}
              sponsor={shown.sponsor}
              subject={t("web.tasks.taskPage.askSponsorToStopTitle", {
                sponsor: shown.sponsorName,
                agent: shown.agent,
              })}
              onClose={closeAction}
              finalFocus={() => menu.current}
              onSend={(words) => {
                if (!lifecycle.open) return;
                view.askSponsor("stop", words);
                closeAction();
                setSent(true);
              }}
            />
          )
        }
      </OverlayPresence>
    </>
  );
}
