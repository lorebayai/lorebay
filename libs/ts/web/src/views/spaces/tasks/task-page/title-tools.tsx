import { useTranslations } from "#translator";
import { ManualCopy } from "@lorebay/ui/manual-copy";
import { copyText } from "../../../../shell/copy-text";
import { OverlayPresence } from "../../../../shell/overlay-presence";
import { Button } from "@lorebay/ui/button";
import { commentLauncher } from "../../comments/comments-panel";
import { Badge } from "@lorebay/ui/badge";
import { IconButton } from "@lorebay/ui/icon-button";
import { Menu, MenuContent, MenuItem, MenuTrigger } from "@lorebay/ui/menu";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import { Ellipsis, History, Info, MessageSquare } from "lucide-react";
import { useRef, useState } from "react";
import { AskSponsorDialog, StopPromptDialog } from "./decision-dialogs";
import {
  OfferAnnouncement,
  OfferDialog,
  OfferMenuItem,
  type OfferMode,
} from "./offer-dialog";
import { hasDetails, isResultPage } from "./review-bar";
import type { TaskView } from "./use-task";
import { VersionSwitcher, resultChoices } from "./version-switcher";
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
  const [action, setAction] = useState<{ task: string; sponsor: boolean }>();
  const [sent, setSent] = useState(false);
  const [copied, setCopied] = useState(false);
  const [manual, setManual] = useState<{ link: string; value: string }>();
  const [manualAttempt, setManualAttempt] = useState(0);
  const [offerMode, setOfferMode] = useState<OfferMode>();
  const menu = useRef<HTMLButtonElement>(null);
  const sponsorName = scene.sponsor.split(" ")[0] ?? scene.sponsor;
  const link = verdictOnly ? undefined : (view.shortLink ?? view.taskHref);
  const canCancelTask = !verdictOnly && view.canCancelTask;
  const offer = view.offer;
  const canOffer = !verdictOnly && view.canAct ? offer?.mode : undefined;
  const showOffer =
    offerMode && (offerMode === canOffer || offer?.pending || offer?.error)
      ? offerMode
      : undefined;
  if (offerMode && !showOffer) setOfferMode(undefined);
  const choices = resultChoices(view);
  const resultPage = hasDetails(view);
  const history = view.content.history;
  const lastCheckpoint = history?.at(-1);
  const phoneHistory =
    view.phone && resultPage && !verdictOnly ? lastCheckpoint : undefined;
  const versionHere = choices.length > 1 && !(view.phone && isResultPage(view));
  const showTools =
    !view.historyRequest &&
    Boolean(
      (!phoneHeader && !verdictOnly && (view.resultComments || versionHere)) ||
      (!phoneHeader && resultPage) ||
      (phoneHeader && (view.resultComments || resultPage)) ||
      phoneHistory ||
      link ||
      canCancelTask ||
      canOffer ||
      view.supplementVerdicts,
    );
  const stop =
    showTools &&
    view.canAct &&
    view.isWorking &&
    link &&
    action?.task === scene.key &&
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
      data-extra-result-actions={
        (!phoneHeader && Boolean(view.resultComments && versionHere)) ||
        undefined
      }
    >
      {!phoneHeader &&
        !view.phone &&
        !verdictOnly &&
        !resultPage &&
        versionHere && <VersionSwitcher view={view} />}
      {!phoneHeader && view.resultComments && !verdictOnly && (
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
      )}
      {!phoneHeader && resultPage && !verdictOnly && (
        <>
          {view.phone ? (
            <IconButton
              icon={Info}
              label={t("web.tasks.taskPage.detailsTab")}
              size="touch"
              onClick={() => {
                view.setDetailsOpen(true);
              }}
            />
          ) : (
            <Button
              variant="ghost"
              leadingIcon={Info}
              onClick={() => {
                view.setDetailsOpen(true);
              }}
            >
              {t("web.tasks.taskPage.detailsTab")}
            </Button>
          )}
          {!view.phone && lastCheckpoint && (
            <Button
              variant="ghost"
              leadingIcon={History}
              onClick={() => {
                view.openHistory(lastCheckpoint.number);
              }}
            >
              {t("web.tasks.taskPage.historyLabel")}
              <Badge variant="total" size="sm" className={css.count}>
                {view.historyPage?.total ?? history?.length}
              </Badge>
            </Button>
          )}
        </>
      )}
      {(link ||
        canOffer ||
        canCancelTask ||
        view.supplementVerdicts ||
        phoneHistory ||
        (phoneHeader && (view.resultComments || resultPage))) && (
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
            {phoneHistory && (
              <MenuItem
                onSelect={() => {
                  view.openHistory(phoneHistory.number);
                }}
              >
                {t("web.tasks.taskPage.historyLabel")}
              </MenuItem>
            )}
            {view.phone && view.canDecideResult && !view.supplementVerdicts && (
              <MenuItem
                onSelect={() => {
                  view.openReview();
                }}
              >
                {t("web.tasks.taskReview.reviewAct")}
              </MenuItem>
            )}
            {view.supplementVerdicts && (
              <>
                <MenuItem
                  onSelect={() => {
                    view.openReview();
                  }}
                >
                  {t("web.tasks.taskReview.reviewAct")}
                </MenuItem>
                {view.canAccept &&
                  !(scene.status === "accepted" || scene.word === "Accepted") &&
                  (scene.status === "returned" ||
                    scene.word === "Returned" ||
                    (!view.decisionAsk &&
                      (view.scene.kind === "result" ||
                        (view.scene.kind === "delivered" &&
                          (scene.status === "to review" ||
                            Boolean(scene.noReviewerReason) ||
                            scene.status === "waiting" ||
                            view.scene.word === "To review" ||
                            view.scene.word === "No reviewer yet" ||
                            view.scene.word === "Waiting on you"))))) && (
                    <MenuItem
                      onSelect={() => {
                        view.showVerdictDialog("accepted");
                      }}
                    >
                      {t("web.tasks.taskReview.acceptResultEllipsis")}
                    </MenuItem>
                  )}
                {!(
                  scene.status === "returned" || scene.word === "Returned"
                ) && (
                  <MenuItem
                    onSelect={() => {
                      view.showVerdictDialog("changes");
                    }}
                  >
                    {t("web.tasks.taskReview.requestChangesEllipsis")}
                  </MenuItem>
                )}
                <MenuItem
                  onSelect={() => {
                    view.showVerdictDialog("declined");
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
                    setAction({ task: scene.key, sponsor: view.isSponsor });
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
            {canOffer && (
              <OfferMenuItem
                onSelect={() => {
                  offer?.reset();
                  setOfferMode(canOffer);
                }}
              />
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
      {offer && (
        <>
          <OfferAnnouncement name={offer.sentTo} />
          <OverlayPresence selection={showOffer}>
            {(mode, lifecycle) => (
              <OfferDialog
                mode={mode}
                lifecycle={lifecycle}
                controls={offer}
                phone={view.phone}
                task={{
                  key: scene.key,
                  id: scene.id,
                  space: scene.spaceId,
                  agent: scene.agent,
                }}
                onClose={() => {
                  setOfferMode(undefined);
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
