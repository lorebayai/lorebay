import { ManualCopy } from "@lorebay/ui/manual-copy";
import { copyText } from "../../../../shell/copy-text";
import { OverlayPresence } from "../../../../shell/overlay-presence";
import { Button } from "@lorebay/ui/button";
import { commentLauncher } from "../../comments/comments-panel";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectList,
  SelectTrigger,
  SelectValue,
} from "@lorebay/ui/select";
import { Icon } from "@lorebay/ui/icon";
import { IconButton } from "@lorebay/ui/icon-button";
import { Menu, MenuContent, MenuItem, MenuTrigger } from "@lorebay/ui/menu";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import { Ellipsis, MessageSquare, Quote } from "lucide-react";
import { useRef, useState } from "react";
import { AskSponsorDialog, StopPromptDialog } from "./decision-dialogs";
import type { TaskView } from "./use-task";
import css from "./frame.module.css";

export function TitleTools({ view }: { view: TaskView }) {
  const { scene } = view;
  const verdictOnly = view.phone && Boolean(view.onCloseFocus);
  const [action, setAction] = useState<{ task: string; sponsor: boolean }>();
  const [sent, setSent] = useState(false);
  const [copied, setCopied] = useState(false);
  const [manual, setManual] = useState<{ link: string; value: string }>();
  const [manualAttempt, setManualAttempt] = useState(0);
  const menu = useRef<HTMLButtonElement>(null);
  const sponsorName = scene.sponsor.split(" ")[0] ?? scene.sponsor;
  const link = verdictOnly ? undefined : (view.shortLink ?? view.taskHref);
  const comments = verdictOnly ? 0 : view.comments;
  const canCancelTask = !verdictOnly && view.canCancelTask;
  const loadingVersion = view.versionPage?.loading;
  const choices =
    view.resultChoices ??
    view.resultVersions?.map((version) => ({
      key: `saved:${String(version)}`,
      label: `Version ${String(version)}`,
      version,
      attempt: version,
      kind: "saved" as const,
    })) ??
    [];
  const activeChoiceKey =
    view.selectedChoice ??
    (view.version > 0
      ? `saved:${String(view.version)}`
      : (choices[0]?.key ?? ""));
  const activeChoice =
    choices.find(({ key }) => key === activeChoiceKey) ?? choices[0];
  const showTools =
    !view.historyRequest &&
    Boolean(
      (!verdictOnly && (view.resultComments || choices.length > 1)) ||
      comments > 0 ||
      link ||
      canCancelTask ||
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
          text: `Finish ${scene.key}, then stop: ${link}`,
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
      data-result-comments={Boolean(view.resultComments) || undefined}
      data-extra-result-actions={
        Boolean(view.resultComments && (comments || choices.length > 1)) ||
        undefined
      }
    >
      {!verdictOnly && choices.length > 1 && (
        <>
          <Select
            value={activeChoice?.key ?? ""}
            readOnly={loadingVersion !== undefined}
            onValueChange={(value) => {
              if (!value) return;
              const picked = choices.find(({ key }) => key === value);
              if (!picked) return;
              if (view.onSelectChoice) {
                view.onSelectChoice(picked.key);
              } else {
                view.onVersionChange(picked.version);
              }
            }}
          >
            <SelectTrigger
              className={css.version}
              aria-label="Result version"
              data-result-version=""
            >
              <SelectValue>
                {activeChoice?.label ?? `Version ${String(view.version)}`}
              </SelectValue>
            </SelectTrigger>
            <SelectContent>
              <SelectList>
                {choices.map((choice) => (
                  <SelectItem key={choice.key} value={choice.key}>
                    {choice.label}
                  </SelectItem>
                ))}
              </SelectList>
            </SelectContent>
          </Select>
          <VisuallyHidden role="status">
            {loadingVersion !== undefined &&
              `Loading version ${String(loadingVersion)}`}
          </VisuallyHidden>
        </>
      )}
      {view.resultComments && !verdictOnly && (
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
          {commentLauncher(view.resultComments, " ")}
        </Button>
      )}
      {comments > 0 && (
        <button
          type="button"
          className={css.comments}
          aria-label={
            view.resultComments
              ? undefined
              : `${view.showComments ? "Close" : "Open"} ${String(comments)} ${comments === 1 ? "comment" : "comments"}`
          }
          aria-expanded={view.showComments}
          onClick={() => {
            view.setTab("result");
            view.setShowComments(!view.showComments);
          }}
        >
          <Icon icon={view.resultComments ? Quote : MessageSquare} />
          {view.resultComments ? `Passage notes ${String(comments)}` : comments}
        </button>
      )}
      {(link || canCancelTask || view.supplementVerdicts) && (
        <Menu presentation={view.phone ? "sheet" : "popover"}>
          <MenuTrigger
            render={
              <IconButton
                ref={menu}
                icon={Ellipsis}
                label={`More for ${scene.title}`}
                data-task-menu=""
                data-cancel-task={canCancelTask || undefined}
              />
            }
          />
          <MenuContent aria-label="Task actions">
            {view.supplementVerdicts && (
              <>
                {view.canAccept &&
                  view.scene.word !== "Accepted" &&
                  (view.scene.word === "Returned" ||
                    (!view.decisionAsk &&
                      (view.scene.kind === "result" ||
                        (view.scene.kind === "delivered" &&
                          (view.scene.word === "To review" ||
                            view.scene.word === "No reviewer yet" ||
                            view.scene.word === "Waiting on you"))))) && (
                    <MenuItem
                      onSelect={() => {
                        view.showVerdictDialog("accepted");
                      }}
                    >
                      Accept result…
                    </MenuItem>
                  )}
                {view.scene.word !== "Returned" && (
                  <MenuItem
                    onSelect={() => {
                      view.showVerdictDialog("changes");
                    }}
                  >
                    Request changes…
                  </MenuItem>
                )}
                <MenuItem
                  onSelect={() => {
                    view.showVerdictDialog("declined");
                  }}
                >
                  Decline…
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
                    ? `Stop prompt for ${scene.agent}…`
                    : `Ask ${sponsorName} to stop ${scene.agent}…`}
                </MenuItem>
              )}
            {canCancelTask && (
              <MenuItem
                onSelect={() => {
                  view.setMode("cancel");
                }}
              >
                Cancel task…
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
                Copy task link
              </MenuItem>
            )}
          </MenuContent>
        </Menu>
      )}
      <VisuallyHidden role="status">
        {sent
          ? `Question sent to ${scene.sponsor}`
          : copied
            ? "Task link copied"
            : ""}
      </VisuallyHidden>
    </span>
  );
  return (
    <>
      {tools}
      {manual && manual.link === link && (
        <ManualCopy
          key={manualAttempt}
          value={manual.value}
          label="Task link to copy by hand"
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
              subject={`Ask ${shown.sponsorName} to stop ${shown.agent}`}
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
