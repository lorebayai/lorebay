"use client";

import { useTranslations } from "#translator";
import { useFormats } from "@lorebay/ui/format";
import type { Translate } from "@lorebay/ui/messages";
import { isReleased } from "../../../../capabilities";
import {
  FrameWebBase,
  PhoneWorkspaceFooter,
} from "../../../../shell/app-frame";
import { AddressStateView } from "../../../../shell/not-found/address-state-view";
import { copyText } from "../../../../shell/copy-text";
import {
  allowedRouteHref,
  isPlainLinkClick,
  sceneScopeKey,
  viewStateKey,
  type SceneNavigation,
} from "../../../../shell/route-navigation";
import {
  useGoalDecisionSubmission,
  type GoalDecisionResult,
} from "../../goals/confirm-achieved/confirm-achieved-view";
import { knowledgeAddress } from "../health/health-model";
import type { ConfirmationPresence } from "../../../../shell/confirm-dialog-presence";
import { refusalText, thrownWrite } from "../../../../shell/action-result";
import { PreviewChangedNotice } from "../../spaces/remove-someone/preview-changed-notice";

import { Button } from "@lorebay/ui/button";
import { Cover, coverColors, type CoverHue } from "@lorebay/ui/cover";
import { ConfirmDialog } from "@lorebay/ui/confirm-dialog";
import { DiffView } from "@lorebay/ui/diff-view";
import { Field, FieldLabel } from "@lorebay/ui/field";
import { FullScreenView } from "@lorebay/ui/full-screen-view";
import { IconButton } from "@lorebay/ui/icon-button";
import { Menu, MenuContent, MenuItem, MenuTrigger } from "@lorebay/ui/menu";
import { Icon } from "@lorebay/ui/icon";
import { Input } from "@lorebay/ui/input";
import { ManualCopy } from "@lorebay/ui/manual-copy";
import {
  MarkdownView,
  type MarkdownEntryLink,
} from "@lorebay/ui/markdown-view";
import { OutcomeLine } from "@lorebay/ui/outcome-line";
import { ReadFirstButton, TextEnd } from "@lorebay/ui/read-first";
import { Notice, type NoticeProps } from "@lorebay/ui/notice";
import { observeBlockScrollEdges } from "@lorebay/ui/scroll-edges";
import { Skeleton } from "@lorebay/ui/skeleton";
import { SheetBand } from "@lorebay/ui/sheet-band";
import { Switch, SwitchThumb } from "@lorebay/ui/switch";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import {
  Agent,
  Dock,
  Face,
  Modal,
  Row,
  RowGroup,
} from "@lorebay/ui/space-list";
import { ChevronDown, Clock, Ellipsis, Link2, X } from "lucide-react";
import {
  useContext,
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { channelArguments, type ProvenanceChannel } from "../library/channel";
import {
  folderHue,
  type Entry,
  type KnowledgeFolderOption,
} from "../library/model";
import { shownWhole } from "../review/review-model";
import {
  attachmentKey,
  draftChanges,
  hasDraftChanges,
  ruleImpact,
  type Draft,
} from "./entry-draft";
import { EntryEditor, type EntryConflict } from "./entry-editor";
import type { InlineUploadState } from "../../tasks/task-page/add-file";
import css from "./entry-workflow.module.css";
import { ProposalEraseEffects } from "./proposal-erase-effects";

export interface EntryVersion {
  n: number;
  draft?: Draft;
  person: string;
  date: string;
  kind: "approved" | "written" | "removed" | "restored" | "erased";
  from?: number;
  takenBack?: { version: number; person: string };
  mayTakeBack?: boolean;
  /** Who wrote an approved version; unset when no one did. */
  writer?: { name: string; forWhom?: string; harness?: string };
  /** How an approval was given; unset when unknown. */
  channel?: ProvenanceChannel;
  ownParty?: string;
  editedBy?: string;
  relayedBy?: string;
  reply?: string;
}

export type EntryDialog =
  | "publish"
  | "discard"
  | "replace-new-draft"
  | "remove"
  | "restore"
  | "erase"
  | "erase-version"
  | "erase-proposal";

export type EntryHistoryDialog = EntryDialog | "not-me";

const isolate = (value: string) => `\u2068${value}\u2069`;

function versionWords(t: Translate, revision: EntryVersion) {
  const { writer } = revision;
  const writerWords = {
    written: writer ? (writer.forWhom ? "for" : "self") : "none",
    writer: writer ? isolate(writer.name) : "",
    forWhom: writer?.forWhom ? isolate(writer.forWhom) : "",
  };
  if (revision.takenBack) {
    return t("web.library.history.voidedBy", {
      person: isolate(revision.takenBack.person),
      from: revision.takenBack.version,
      ...writerWords,
    });
  }
  switch (revision.kind) {
    case "removed":
      return t("web.library.history.removed");
    case "restored":
      return t("web.library.history.restoredBy", {
        person: isolate(revision.person),
        from: revision.from ?? "",
        ...writerWords,
      });
    case "erased":
      return revision.person
        ? t("web.library.history.erasedBy", {
            person: isolate(revision.person),
          })
        : t("web.library.history.statusErased");
    case "written":
      return t("web.library.history.written");
    default:
      return approvedWords(t, revision);
  }
}

function versionRowWords(t: Translate, version: EntryVersion) {
  if (version.person && !version.takenBack) {
    const person = isolate(version.person);
    if (version.kind === "written") {
      return t("web.library.history.writtenBy", { person });
    }
    if (version.kind === "removed") {
      return t("web.library.history.rowRemovedBy", { person });
    }
  }
  return versionWords(t, version);
}

function approvedWords(t: Translate, { channel, writer }: EntryVersion) {
  return t("web.library.history.approved", {
    ...channelArguments(channel),
    written: writer ? (writer.forWhom ? "for" : "self") : "none",
    writer: writer ? isolate(writer.name) : "",
    forWhom: writer?.forWhom ? isolate(writer.forWhom) : "",
  });
}

function EntryFold({
  title,
  children,
}: {
  title: string;
  children: ReactNode;
}) {
  return (
    <details className={css.fold}>
      <summary>
        {title}
        <Icon icon={ChevronDown} size="sm" />
      </summary>
      {children}
    </details>
  );
}

export function historyActionsFor(
  version: EntryVersion | undefined,
  currentVersion: number | undefined,
  canRestore: boolean,
  canVoid: (version: EntryVersion) => boolean,
) {
  if (!version) return undefined;
  const restore =
    Boolean(version.draft) &&
    version.kind !== "erased" &&
    canRestore &&
    (version.n !== currentVersion || version.kind === "removed");
  const takeBack = canVoid(version);
  return restore || takeBack ? { restore, takeBack } : undefined;
}

export type EntryHistoryActionsProps = {
  phone: boolean;
  restore?: boolean;
  takeBack?: boolean;
  asProposal: boolean;
  disabled?: boolean;
  notMeDisabled?: boolean;
  onDialog: (dialog: EntryHistoryDialog) => void;
};

export function EntryHistoryActions({
  phone,
  restore,
  takeBack,
  asProposal,
  disabled,
  notMeDisabled,
  onDialog,
}: EntryHistoryActionsProps) {
  const t = useTranslations();
  if (!restore && !takeBack) return null;
  const size = phone ? "touch" : "lg";
  const className = phone ? css.historyTouchAction : undefined;
  const actions = (
    <>
      {restore && (
        <Button
          className={className}
          size={size}
          variant="secondary"
          data-confirm="restore"
          disabled={disabled}
          onClick={() => {
            onDialog("restore");
          }}
        >
          {asProposal
            ? t("web.library.history.proposeRestore")
            : t("web.library.history.useVersionAgain")}
        </Button>
      )}
      {takeBack && (
        <Button
          className={className}
          size={size}
          variant="secondary"
          data-confirm="not-me"
          disabled={notMeDisabled}
          onClick={() => {
            onDialog("not-me");
          }}
        >
          {t("web.library.history.notMe")}
        </Button>
      )}
    </>
  );
  return phone ? (
    <PhoneWorkspaceFooter>
      <div
        className={css.phoneDock}
        role="group"
        aria-label={t("web.library.history.actionsLabel")}
      >
        <Dock>
          <div className={css.phoneDockActions}>{actions}</div>
        </Dock>
      </div>
    </PhoneWorkspaceFooter>
  ) : (
    actions
  );
}

export type EntryHistoryProps = SceneNavigation & {
  entry: Entry;
  hue?: CoverHue;
  versions: readonly EntryVersion[];
  currentVersion: number | undefined;
  selected: number;
  initialStep?: "list" | "detail";
  phone: boolean;
  canRestore: boolean;
  asProposal: boolean;
  canErase: boolean;
  eraseDisabled?: boolean;
  canVoid: (version: EntryVersion) => boolean;
  disabled?: boolean;
  notMeDisabled?: boolean;
  entryLinks?: Readonly<Record<string, MarkdownEntryLink>>;
  onSelect: (n: number) => void;
  onBack: () => void;
  onDialog: (dialog: EntryHistoryDialog) => void;
};

export function EntryHistory({
  entry,
  hue: hueProp,
  versions,
  currentVersion,
  selected,
  initialStep = "list",
  phone,
  canRestore,
  asProposal,
  canErase,
  eraseDisabled,
  canVoid,
  disabled,
  notMeDisabled,
  entryLinks,
  onSelect,
  onBack,
  onDialog,
  ...scope
}: EntryHistoryProps) {
  const t = useTranslations();
  const frameBase = useContext(FrameWebBase);
  const webBase = scope.webBase ?? frameBase;
  const [compareNow, setCompareNow] = useState(true);
  const [comparePrevious, setComparePrevious] = useState(false);
  const [phoneStep, setPhoneStep] = useState<"list" | "detail">(initialStep);
  const [copiedLink, setCopiedLink] = useState<"copied" | "failed" | null>(
    null,
  );
  const [manualCopy, setManualCopy] = useState<string>();
  const [seenSelected, setSeenSelected] = useState(selected);
  const [seenInitialStep, setSeenInitialStep] = useState(initialStep);
  if (selected !== seenSelected || initialStep !== seenInitialStep) {
    const initialChanged = initialStep !== seenInitialStep;
    const selectedChanged = selected !== seenSelected;
    setSeenSelected(selected);
    setSeenInitialStep(initialStep);
    if (initialChanged) setPhoneStep(initialStep);
    else if (selectedChanged && initialStep === "detail")
      setPhoneStep("detail");
    if (selectedChanged) {
      setComparePrevious(false);
      setCopiedLink(null);
      setManualCopy(undefined);
    }
  }
  const columnRef = useRef<HTMLElement>(null);
  const paperRef = useRef<HTMLElement>(null);
  useLayoutEffect(() => {
    if (!phone && columnRef.current)
      return observeBlockScrollEdges(columnRef.current);
  }, [phone]);
  useLayoutEffect(() => {
    if (!phone && paperRef.current)
      return observeBlockScrollEdges(paperRef.current);
  }, [phone, selected]);
  if (!entry.id || !knowledgeAddress({ ...scope, webBase }))
    return <AddressStateView state="unknown" phone={phone} onBack={onBack} />;
  const canWrite = scope.navigation.permissions?.has("write_content") === true;
  const chosen = versions.find(({ n }) => n === selected) ?? versions[0];
  const chosenDraft = chosen?.kind === "erased" ? undefined : chosen?.draft;
  const current = versions.find(({ n }) => n === currentVersion);
  const phoneRemovalVersion =
    phone && entry.removed && current?.kind === "removed"
      ? current.n
      : undefined;
  const isNow = Boolean(chosen && current && chosen.n === current.n);
  const canCompareNow = Boolean(
    chosen &&
    !isNow &&
    chosen.kind !== "erased" &&
    chosen.kind !== "removed" &&
    chosenDraft &&
    current?.draft,
  );
  const prior =
    chosenDraft &&
    chosen &&
    versions.find(
      ({ n, draft, kind }) =>
        n < chosen.n && kind !== "erased" && Boolean(draft),
    );
  const approval = entry.approver;
  const relayTool =
    chosen &&
    approval &&
    approval.name === chosen.relayedBy &&
    approval.forWhom?.name === chosen.person
      ? approval.harness?.trim()
      : undefined;
  const hue = hueProp ?? folderHue(entry.canonicalPath?.[0] ?? "");
  const actions = historyActionsFor(
    chosen,
    current?.n,
    canRestore && canWrite,
    canVoid,
  );
  const renderBylineAvatar = (item: EntryVersion) =>
    item.writer &&
    item.writer.forWhom &&
    item.writer.name === item.person &&
    item.kind === "written" ? (
      <Agent name={item.writer.name} harness={item.writer.harness} />
    ) : (
      <Face name={item.person} />
    );
  const renderRowAvatar = (item: EntryVersion) =>
    item.writer?.forWhom &&
    item.kind !== "erased" &&
    item.kind !== "removed" &&
    item.kind !== "restored" ? (
      <Agent name={item.writer.name} harness={item.writer.harness} />
    ) : (
      <Face name={item.person} />
    );
  const rows = (
    <ul className={css.versionList}>
      {versions.map((item) => {
        const status =
          item.kind === "removed" && item.n !== phoneRemovalVersion
            ? t("web.library.history.statusRemoved")
            : item.kind === "erased"
              ? t("web.library.history.statusErased")
              : item.n === current?.n
                ? t("web.library.history.statusCurrent")
                : undefined;
        const active = !phone && item.n === chosen?.n;
        return (
          <li key={item.n}>
            <button
              type="button"
              className={css.versionRow}
              data-selected={active || undefined}
              aria-current={active ? "true" : undefined}
              onClick={() => {
                onSelect(item.n);
                setComparePrevious(false);
                if (phone) setPhoneStep("detail");
              }}
            >
              {phone ? renderRowAvatar(item) : <Icon icon={Clock} size="sm" />}
              <span className={css.versionDate}>{item.date}</span>
              <VisuallyHidden>
                {t("web.library.history.versionShort", { version: item.n })}
              </VisuallyHidden>
              {item.n === phoneRemovalVersion && (
                <VisuallyHidden>
                  {t("web.library.history.statusRemoved")}
                </VisuallyHidden>
              )}
              {status && <span className={css.versionStatus}>{status}</span>}
              {!phone && (
                <span className={css.versionActor}>
                  {renderRowAvatar(item)}
                </span>
              )}
            </button>
          </li>
        );
      })}
    </ul>
  );
  const showDiffVsNow = canCompareNow && compareNow && !comparePrevious;
  const showDiffVsPrior = Boolean(
    chosenDraft &&
    chosen?.kind !== "removed" &&
    prior?.draft &&
    comparePrevious,
  );
  const diffBefore = showDiffVsNow
    ? chosenDraft
    : showDiffVsPrior
      ? prior?.draft
      : undefined;
  const diffAfter = showDiffVsNow
    ? current?.draft
    : showDiffVsPrior
      ? chosenDraft
      : undefined;
  const diffContent =
    chosenDraft &&
    (chosen?.kind === "removed" ? (
      <p>
        {t.rich("web.library.history.leftFolder", {
          folder: chosenDraft.folder,
          value: (chunks) => <bdi>{chunks}</bdi>,
        })}
      </p>
    ) : diffBefore && diffAfter ? (
      <DiffView
        path={diffAfter.folder}
        title={diffAfter.name}
        entries={entryLinks}
        header="legend"
        inlineSummary
        surface="embedded"
        context="full"
        changes={[
          {
            byline: null,
            summary: { before: diffBefore.summary, after: diffAfter.summary },
            body: { before: diffBefore.body, after: diffAfter.body },
          },
        ]}
      />
    ) : (
      <MarkdownView markdown={chosenDraft.body} entries={entryLinks} />
    ));

  const removalByline = entry.removed && (
    <p className={css.byline}>
      {t.rich("web.library.history.removedBy", {
        name: entry.removed.name,
        date: entry.removed.date,
        person: (chunks) => (
          <>
            <Face name={entry.removed?.name ?? ""} /> <bdi>{chunks}</bdi>
          </>
        ),
        when: (chunks) => <span>{chunks}</span>,
      })}
    </p>
  );

  if (phone && phoneStep === "list") {
    return (
      <section
        className={css.page}
        data-workflow="history"
        data-phone=""
        data-step="list"
      >
        <Cover
          title={entry.name}
          note={t("web.library.history.versionsTitle")}
          hue={hue}
          variant="entry"
          phoneBack={{
            label: t("web.library.client.backToEntry"),
            iconOnly: true,
            onBack,
          }}
        />
        {removalByline}
        {rows}
      </section>
    );
  }

  return (
    <section
      className={css.page}
      data-workflow="history"
      data-phone={phone || undefined}
      data-step={phone ? "detail" : undefined}
    >
      {!phone && (
        <aside ref={columnRef} className={css.historyColumn} data-column="">
          <div className={css.historyColumnHead}>
            <h2 className={css.historyEntryTitle}>{entry.name}</h2>
            <p className={css.historyGroupLabel}>
              {t("web.library.history.versionsTitle")}
            </p>
          </div>
          {rows}
        </aside>
      )}
      {chosen && (
        <div className={css.historyPane}>
          <Cover
            title={chosen.date}
            note={phone ? entry.name : undefined}
            hue={hue}
            variant="entry"
            phoneBack={
              phone
                ? {
                    label: t("web.library.history.backToVersions"),
                    iconOnly: true,
                    onBack: () => {
                      setPhoneStep("list");
                    },
                  }
                : undefined
            }
          >
            <div className={css.coverControls}>
              {!phone && canCompareNow && (
                <label className={css.compareToggle}>
                  <span>{t("web.library.history.showDiffNow")}</span>
                  <Switch
                    checked={compareNow && !comparePrevious}
                    onCheckedChange={(checked) => {
                      setCompareNow(checked);
                      if (checked) setComparePrevious(false);
                    }}
                  >
                    <SwitchThumb />
                  </Switch>
                </label>
              )}
              <Menu presentation={phone ? "sheet" : "popover"}>
                <MenuTrigger
                  render={
                    <IconButton
                      className={css.coverIcon}
                      icon={Ellipsis}
                      label={t("web.library.history.versionActionsLabel")}
                    />
                  }
                />
                <MenuContent>
                  <MenuItem
                    onSelect={() => {
                      const url = new URL(window.location.href);
                      url.searchParams.set("r", String(chosen.n));
                      const href = url.href;
                      void copyText(href).then(
                        () => {
                          setManualCopy(undefined);
                          setCopiedLink("copied");
                        },
                        () => {
                          setManualCopy(href);
                          setCopiedLink("failed");
                        },
                      );
                    }}
                  >
                    {t("web.library.history.copyLink")}
                  </MenuItem>
                  {canErase &&
                    Boolean(chosenDraft) &&
                    chosen.kind !== "removed" && (
                      <MenuItem
                        disabled={eraseDisabled}
                        onSelect={() => {
                          onDialog("erase-version");
                        }}
                      >
                        {t("web.library.history.eraseVersionForGood")}
                      </MenuItem>
                    )}
                  {entry.removed && canErase && (
                    <MenuItem
                      disabled={eraseDisabled}
                      onSelect={() => {
                        onDialog("erase");
                      }}
                    >
                      {t("web.knowledgeErase.eraseVerb")}
                    </MenuItem>
                  )}
                </MenuContent>
              </Menu>
            </div>
          </Cover>
          <section
            ref={paperRef}
            className={css.historyPaper}
            tabIndex={phone ? undefined : 0}
            aria-label={t("web.library.history.versionDetailsLabel", {
              version: chosen.n,
            })}
          >
            <div className={css.historyMain}>
              {chosen.n !== phoneRemovalVersion && (
                <div className={css.versionByline}>
                  <div className={css.versionIdentity}>
                    {renderBylineAvatar(chosen)}
                    <div>
                      <strong>{chosen.person}</strong>
                      <p>{versionWords(t, chosen)}</p>
                    </div>
                  </div>
                </div>
              )}
              {copiedLink && (
                <>
                  <Notice
                    tone={copiedLink === "copied" ? "success" : "warning"}
                    role="status"
                  >
                    {copiedLink === "copied"
                      ? t("web.library.view.linkCopied")
                      : t("web.library.view.copyLinkManually")}
                  </Notice>
                  {manualCopy && (
                    <ManualCopy
                      value={manualCopy}
                      label={t("web.library.view.linkLabel")}
                    />
                  )}
                </>
              )}
              {removalByline}
              {chosen.kind !== "erased" && chosen.ownParty && (
                <p>{chosen.ownParty}</p>
              )}
              {chosen.kind !== "erased" && chosen.editedBy && (
                <p>{chosen.editedBy}</p>
              )}
              {chosen.kind !== "erased" && chosen.relayedBy && chosen.reply && (
                <div className={css.relayProof}>
                  <Agent
                    name={chosen.relayedBy}
                    label
                    labelContent={
                      relayTool
                        ? t.rich("web.library.history.relayedReplyFrom", {
                            agent: chosen.relayedBy,
                            tool: relayTool,
                            who: (chunks) => <bdi>{chunks}</bdi>,
                            from: (chunks) => <bdi>{chunks}</bdi>,
                          })
                        : t.rich("web.library.history.relayedReply", {
                            agent: chosen.relayedBy,
                            who: (chunks) => <bdi>{chunks}</bdi>,
                          })
                    }
                  />
                  <q>{chosen.reply}</q>
                </div>
              )}
              {phone && (showDiffVsNow || showDiffVsPrior) ? (
                <SheetBand>{diffContent}</SheetBand>
              ) : (
                diffContent
              )}
              {actions && !phone && (
                <div className={css.restoreRow}>
                  {actions.restore && (
                    <Button
                      size="lg"
                      variant="secondary"
                      data-confirm="restore"
                      disabled={disabled}
                      onClick={() => {
                        onDialog("restore");
                      }}
                    >
                      {asProposal
                        ? t("web.library.history.proposeRestore")
                        : t("web.library.history.useVersionAgain")}
                    </Button>
                  )}
                  {actions.takeBack && (
                    <Button
                      size="lg"
                      variant="secondary"
                      data-confirm="not-me"
                      disabled={notMeDisabled}
                      onClick={() => {
                        onDialog("not-me");
                      }}
                    >
                      {t("web.library.history.notMe")}
                    </Button>
                  )}
                </div>
              )}
            </div>
            <aside className={css.historySide}>
              <div className={css.historyDetailsFold}>
                <EntryFold title={t("web.library.history.details")}>
                  <div className={css.historyDetails}>
                    <p>
                      {t("web.library.history.versionShort", {
                        version: chosen.n,
                      })}{" "}
                      · {versionRowWords(t, chosen)} ·{" "}
                      <span>{chosen.date}</span>
                    </p>
                    {phone && canCompareNow && (
                      <label className={css.compareToggleInline}>
                        <Switch
                          checked={compareNow && !comparePrevious}
                          onCheckedChange={(checked) => {
                            setCompareNow(checked);
                            if (checked) setComparePrevious(false);
                          }}
                        >
                          <SwitchThumb />
                        </Switch>
                        <span>{t("web.library.history.showDiffNow")}</span>
                      </label>
                    )}
                    {chosenDraft &&
                      chosen.kind !== "removed" &&
                      prior?.draft && (
                        <label className={css.compareToggleInline}>
                          <Switch
                            checked={comparePrevious}
                            onCheckedChange={(checked) => {
                              setComparePrevious(checked);
                            }}
                          >
                            <SwitchThumb />
                          </Switch>
                          <span>
                            {t("web.library.history.comparePrevious")}
                          </span>
                        </label>
                      )}
                  </div>
                </EntryFold>
              </div>
              <div className={css.historyDetailsOpen}>
                <h2 className={css.historySideTitle}>
                  {t("web.library.history.details")}
                </h2>
                <div className={css.historyDetails}>
                  <p>
                    {t("web.library.history.versionShort", {
                      version: chosen.n,
                    })}
                  </p>
                  {chosenDraft && chosen.kind !== "removed" && prior?.draft && (
                    <label className={css.compareToggleInline}>
                      <Switch
                        checked={comparePrevious}
                        onCheckedChange={(checked) => {
                          setComparePrevious(checked);
                        }}
                      >
                        <SwitchThumb />
                      </Switch>
                      <span>{t("web.library.history.comparePrevious")}</span>
                    </label>
                  )}
                </div>
              </div>
            </aside>
          </section>
          {actions && phone && (
            <EntryHistoryActions
              {...actions}
              phone
              asProposal={asProposal}
              disabled={disabled}
              notMeDisabled={notMeDisabled}
              onDialog={onDialog}
            />
          )}
        </div>
      )}
    </section>
  );
}

export type EntryEditorPageProps = SceneNavigation & {
  phone: boolean;
  hue?: CoverHue;
  formId: string;
  spaceName: string;
  base: Draft;
  draft: Draft;
  entries: readonly Entry[];
  folders: readonly (string | KnowledgeFolderOption)[];
  creating: boolean;
  canSetReviewDate: boolean;
  canAttach?: boolean;
  canMarkRule?: boolean;
  namesFolder?: boolean;
  skipDuplicateCheck?: boolean;
  impact: ReturnType<typeof ruleImpact>;
  blocked?: string;
  today: string;
  removedSecrets?: number;
  conflict?: EntryConflict;
  allowUnchanged?: boolean;
  onResolveConflict?: (keep: boolean) => void;
  onUndoUseLatest?: () => void;
  mergedBy?: string;
  removed?: { who?: string; date?: string };
  onKeepAsNew?: () => void;
  onUpdate: (draft: Draft) => void;
  folderOf: (id: string) => string;
  entryHref: (id: string) => string | undefined;
  entryLinks?: Readonly<Record<string, MarkdownEntryLink>>;
  actions?: ReactNode;
  contributor?: boolean;
  overlay?: ReactNode;
  spaceBanner?: ReactNode;
  onBack: () => void;
  onDialog: (dialog: EntryDialog) => void;
  focusTitle?: boolean;
  draftSaved?: boolean;
  hasSavedDraft?: boolean;
  onDeleteDraft?: () => void;
  waitingBand?: ReactNode;
  attachmentUpload?: InlineUploadState;
  onRetryAttachment?: () => void;
  onAttachmentChange?: (file?: File) => void;
};

export function EditorWaitingBand({
  hue,
  phone,
  actor,
  count = 1,
  label,
  onReview,
}: {
  hue: CoverHue;
  phone: boolean;
  actor?: {
    name: string;
    bareName?: string;
    harness?: string;
    type?: "agent" | "person";
  };
  count?: number;
  label: string;
  onReview: () => void;
}) {
  const t = useTranslations();
  return (
    <div className={[css.waitingBand, coverColors(hue)].join(" ")}>
      {actor && (
        <span className={css.waitingBandActor}>
          {actor.type === "person" ? (
            <Face name={actor.name} size={phone ? "sm" : undefined} />
          ) : (
            <Agent
              name={actor.name}
              bareName={actor.bareName}
              harness={actor.harness}
              tileSize={phone ? "sm" : undefined}
            />
          )}
        </span>
      )}
      <p>
        {actor
          ? t.rich("web.library.reading.wantsToChange", {
              actor: actor.bareName ?? actor.name,
              name: (chunks) => <bdi>{chunks}</bdi>,
            })
          : t("web.library.reading.changeWaitingCount", { count })}
      </p>
      <Button
        variant="secondary"
        size={phone ? "touch" : "md"}
        density={phone ? "compact" : undefined}
        onClick={onReview}
      >
        {label}
      </Button>
    </div>
  );
}

export function EntryEditorPage({
  phone,
  hue = "rules",
  formId,
  spaceName,
  base,
  draft,
  entries,
  folders,
  creating,
  canSetReviewDate,
  canAttach,
  canMarkRule = true,
  namesFolder,
  skipDuplicateCheck,
  impact,
  blocked,
  today,
  removedSecrets,
  conflict,
  allowUnchanged,
  onResolveConflict,
  onUndoUseLatest,
  mergedBy,
  removed,
  onKeepAsNew,
  onUpdate,
  folderOf,
  entryHref,
  entryLinks,
  actions,
  contributor = false,
  overlay,
  spaceBanner,
  onBack,
  onDialog,
  focusTitle,
  draftSaved = false,
  hasSavedDraft = false,
  onDeleteDraft,
  waitingBand,
  attachmentUpload,
  onRetryAttachment,
  onAttachmentChange,
  ...scope
}: EntryEditorPageProps) {
  const t = useTranslations();
  const frameBase = useContext(FrameWebBase);
  const page = useRef<HTMLElement>(null);
  // The control that opened the editor is gone, so focus would fall to the document.
  useLayoutEffect(() => {
    if (focusTitle)
      page.current?.querySelector<HTMLElement>("[data-draft-title]")?.focus();
  }, [focusTitle]);
  const webBase = scope.webBase ?? frameBase;
  const { navigation, spaceId } = scope;
  const allowed =
    navigation.permissions?.has("write_content") === true ||
    (blocked !== undefined &&
      navigation.permissions?.has("read_content") === true);
  if (!knowledgeAddress({ ...scope, webBase }) || !allowed)
    return <AddressStateView state="unknown" phone={phone} />;
  // The editor says why it is closed above the text, where it is read first.
  const blockedNotice = blocked && (
    <div className={css.editorNotes} data-blocked>
      <Notice tone="warning" role="status">
        {blocked}
      </Notice>
    </div>
  );
  const editor = (
    <EntryEditor
      draft={draft}
      header={(titleNode, options) => (
        <Cover
          title={draft.name}
          titleNode={titleNode}
          hue={hue}
          variant="entry"
          phoneBack={
            phone
              ? { label: t("web.library.history.closeEditor"), onBack }
              : undefined
          }
        >
          <div className={css.editorControls}>
            {draftSaved && (
              <span role="status" className={css.draftSaved}>
                {t("web.library.editor.draftSaved")}
              </span>
            )}
            {options}
            {!phone && actions}
          </div>
        </Cover>
      )}
      spaceName={spaceName}
      initial={base}
      update={onUpdate}
      entries={entries}
      availableFolders={folders}
      folderOf={folderOf}
      phone={phone}
      canAttach={canAttach ?? isReleased("web_uploads", navigation.released)}
      impact={impact}
      blocked={blocked}
      creating={creating}
      formId={formId}
      canSetReviewDate={canSetReviewDate}
      canMarkRule={canMarkRule}
      namesFolder={namesFolder}
      skipDuplicateCheck={skipDuplicateCheck}
      allowUnchanged={allowUnchanged}
      hasSavedDraft={hasSavedDraft}
      onDeleteDraft={onDeleteDraft}
      waitingBand={waitingBand}
      attachmentUpload={attachmentUpload}
      onRetryAttachment={onRetryAttachment}
      onAttachmentChange={onAttachmentChange}
      folderHue={hue}
      removedSecrets={removedSecrets}
      conflict={conflict}
      onResolveConflict={onResolveConflict}
      onUndoUseLatest={onUndoUseLatest}
      mergedBy={mergedBy}
      removed={removed}
      onKeepAsNew={onKeepAsNew}
      today={today}
      entryHref={(id) =>
        allowedRouteHref(webBase, navigation, entryHref(id), "knowledge", {
          spaceId,
        })
      }
      entryLinks={entryLinks}
      onConfirm={() => {
        onDialog("publish");
      }}
    />
  );
  if (phone)
    return (
      <FullScreenView
        active
        title={creating ? t("web.library.history.newEntry") : base.name}
        className={css.phoneEditor}
        customHeader
        actionLayout="stack"
        actions={actions}
        onDismiss={onBack}
      >
        {spaceBanner}
        {blockedNotice}
        {/* A scrolling sheet body is a region, where a bare cover header reads as a page banner. */}
        <section>{editor}</section>
        <div className={css.editorNotes}>
          <EntryEditorNotes
            spaceName={spaceName}
            base={base}
            draft={draft}
            contributor={contributor}
            restriction={impact.restriction}
          />
        </div>
        {overlay}
      </FullScreenView>
    );
  return (
    <section ref={page} className={css.page} data-workflow="editor">
      {spaceBanner}
      {blockedNotice}
      {editor}
      <div className={css.editorNotes}>
        <EntryEditorNotes
          spaceName={spaceName}
          base={base}
          draft={draft}
          contributor={contributor}
          restriction={impact.restriction}
        />
      </div>
    </section>
  );
}

export type EntryEditorActionsProps = {
  phone: boolean;
  formId: string;
  spaceName: string;
  base: Draft;
  draft: Draft;
  contributor: boolean;
  restriction?: string;
  conflict?: boolean;
  removed?: boolean;
  busy?: boolean;
  submitLabel?: string;
  allowUnchanged?: boolean;
  onClose: (dirty: boolean) => void;
};

function EntryEditorNotes({
  spaceName,
  base,
  draft,
  contributor,
  restriction,
}: {
  spaceName: string;
  base: Draft;
  draft: Draft;
  contributor: boolean;
  restriction?: string;
}) {
  const t = useTranslations();
  return (
    <>
      {contributor && (
        <p className={css.approvalNote}>
          {t.rich("web.library.history.contributorApproval", {
            space: spaceName,
            value: (chunks) => <bdi>{chunks}</bdi>,
          })}
        </p>
      )}
      {contributor && Boolean(draft.rule || base.rule) && (
        <p role="status" className={css.approvalNote}>
          {t("web.library.history.ruleEditorUnapprovable")}
        </p>
      )}
      {restriction && (
        <p role="status" className={css.restriction}>
          {restriction}
        </p>
      )}
    </>
  );
}

export function EntryEditorActions({
  phone,
  formId,
  base,
  draft,
  contributor,
  restriction,
  conflict,
  removed,
  busy = false,
  submitLabel,
  allowUnchanged = false,
  onClose,
}: EntryEditorActionsProps) {
  const t = useTranslations();
  const dirty = hasDraftChanges(draft, base);
  const size = "lg";
  const cancel = (
    <IconButton
      type="button"
      icon={X}
      className={css.editorClose}
      label={t("web.library.history.closeEditor")}
      disabled={busy}
      onClick={() => {
        onClose(dirty);
      }}
    />
  );
  const publish = (
    <Button
      variant="primary"
      className={phone ? undefined : css.editorPublish}
      size={phone ? "touch" : size}
      type="submit"
      form={formId}
      data-confirm="publish"
      disabled={
        busy ||
        !(dirty || allowUnchanged) ||
        !draft.name.trim() ||
        !draft.summary.trim() ||
        !draft.body.trim() ||
        !draft.folder.trim() ||
        Boolean(restriction) ||
        Boolean(conflict) ||
        Boolean(removed)
      }
      focusableWhenDisabled
    >
      {submitLabel ??
        (contributor
          ? t("web.library.history.sendForApproval")
          : t("web.library.history.publish"))}
    </Button>
  );
  if (phone) return publish;
  return (
    <div className={css.editorControls}>
      {cancel}
      {publish}
    </div>
  );
}

export function EntryRemovalNotice({
  message,
  tone = "warning",
}: {
  message: string;
  tone?: NoticeProps["tone"];
}) {
  const notice = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const frame = requestAnimationFrame(() => {
      notice.current?.focus({ preventScroll: true });
      notice.current?.scrollIntoView({ block: "nearest" });
    });
    return () => {
      cancelAnimationFrame(frame);
    };
  }, [message]);
  return (
    <Notice
      ref={notice}
      tone={tone}
      role="status"
      tabIndex={-1}
      className={css.removalNotice}
    >
      {message}
    </Notice>
  );
}

export type EntryConfirmationProps = SceneNavigation & {
  presence?: ConfirmationPresence;
  dialog: EntryDialog;
  refusalAction?: { label: string; onClick: () => void };
  publish?: {
    outcome: GoalDecisionResult;
    submit: (run: () => Promise<GoalDecisionResult>) => void;
    action?: { label: string; onClick: () => void };
  };
  waitingChanges?: number;
  waitingAuthors?: readonly string[];
  replaceDraftTitle?: string;
  spaceName: string;
  creating?: boolean;
  entryLinks?: Readonly<Record<string, MarkdownEntryLink>>;
  name: string;
  base: Draft;
  draft: Draft;
  version: EntryVersion | undefined;
  phone: boolean;
  disabled?: boolean;
  /** Current Owner authority to erase this record. */
  canErase?: boolean;
  erasePreview?: {
    scopeKey: string;
    generation: number;
    loading: boolean;
    items?: readonly string[];
    changed?: boolean;
    nameMismatch?: boolean;
  };
  /** Whether the server sends email (adds email recall warning on erase). */
  emailOffered?: boolean;
  /** Whether the selected version is the only remaining content version. */
  onlyVersion?: boolean;
  /** Whether the entry is already removed (adjusts non-last version erase copy). */
  entryRemoved?: boolean;
  contributor: boolean;
  pathTaken?: boolean;
  pathConflict?: (name: string) => boolean;
  ruleLimit: { used: number; max: number };
  recordId: string;
  revision: string | number;
  onClose: () => void;
  onConfirm: (
    path: string | undefined,
    subject: {
      namespace: string;
      spaceId: string;
      recordId: string;
      operation: EntryDialog;
      revision: string | number;
      version?: number;
      confirmationName?: string;
      draft: Readonly<Draft>;
    },
  ) => GoalDecisionResult | Promise<GoalDecisionResult>;
  incoming?: readonly { id: string; title: string; folder: string }[];
  container?: HTMLElement;
  /** Approving an edited proposal: the button waits until the difference was on screen. */
  review?: {
    textKey: string;
    verb: string;
    limit?: { text: string; restriction?: string };
  };
};

export function EntryConfirmation({
  presence,
  dialog,
  refusalAction,
  publish,
  waitingChanges = 0,
  waitingAuthors = [],
  replaceDraftTitle,
  spaceName,
  creating = false,
  entryLinks,
  name,
  base,
  draft,
  version,
  phone,
  disabled,
  canErase,
  erasePreview,
  emailOffered = false,
  onlyVersion = false,
  entryRemoved = false,
  contributor,
  pathTaken,
  pathConflict,
  ruleLimit,
  onClose,
  onConfirm,
  incoming,
  container,
  review,
  recordId,
  revision,
  ...scope
}: EntryConfirmationProps) {
  const t = useTranslations();
  const format = useFormats();
  const frameBase = useContext(FrameWebBase);
  const webBase = scope.webBase ?? frameBase;
  const { namespace, spaceId, navigation } = scope;
  const key =
    erasePreview?.scopeKey ??
    viewStateKey(
      sceneScopeKey(scope, recordId),
      dialog,
      revision,
      dialog === "erase-version" ? undefined : version?.n,
    );
  const submission = useGoalDecisionSubmission(
    viewStateKey(key, erasePreview?.generation),
    { retryOnUnknown: true },
  );
  const typedName = useRef("");
  const formId = useId();
  const collisionId = useId();
  const [renaming, setPath] = useState<{ key: string; path: string }>();
  const path = renaming?.key === key ? renaming.path : "";
  const publishing = dialog === "publish";
  const publishesDirectly = publishing && (!contributor || Boolean(publish));
  const currentSubmission = publishesDirectly && publish ? publish : submission;
  const { outcome, submit } = currentSubmission;
  const lockScope = outcome?.kind === "pending" || outcome?.kind === "unknown";
  const [dialogScope, setDialogScope] = useState({ key, onlyVersion });
  if (dialogScope.key !== key) {
    setDialogScope({ key, onlyVersion });
  } else if (!lockScope && dialogScope.onlyVersion !== onlyVersion) {
    setDialogScope({ key, onlyVersion });
  }
  const lockedOnlyVersion =
    dialogScope.key === key && lockScope
      ? dialogScope.onlyVersion
      : onlyVersion;
  const dialogKey = erasePreview ? key : `${key}:${String(lockedOnlyVersion)}`;
  const sendingPublish = publishesDirectly && outcome?.kind === "pending";
  const erasing =
    dialog === "erase" ||
    dialog === "erase-version" ||
    dialog === "erase-proposal";
  const versionAction = dialog === "erase-version" || dialog === "restore";
  const resolvingErase =
    erasing && (outcome !== undefined || erasePreview?.changed === true);
  const allowed =
    (sendingPublish ||
      dialog === "discard" ||
      dialog === "replace-new-draft" ||
      erasing ||
      navigation.permissions?.has("write_content") === true) &&
    (!erasing || canErase === true) &&
    (resolvingErase || !versionAction || version?.kind !== "erased") &&
    (resolvingErase ||
      dialog !== "erase-version" ||
      (version !== undefined && version.kind !== "removed"));
  const cannotSubmit =
    !allowed ||
    disabled ||
    erasePreview?.loading ||
    erasePreview?.nameMismatch ||
    (outcome !== undefined &&
      outcome.kind !== "refused" &&
      outcome.kind !== "unknown") ||
    (outcome?.kind === "refused" &&
      dialog === "erase-version" &&
      (version === undefined ||
        version.kind === "erased" ||
        version.kind === "removed")) ||
    presence?.open === false;
  if (!allowed || !recordId || !knowledgeAddress({ ...scope, webBase }))
    return null;
  function confirm(nextPath?: string) {
    if (cannotSubmit) return;
    if (dialog === "discard") {
      void onConfirm(nextPath, {
        namespace,
        spaceId,
        recordId,
        operation: dialog,
        revision,
        version: version?.n,
        draft: { ...draft },
      });
      return;
    }
    submit(async () => {
      try {
        return (
          (await onConfirm(nextPath, {
            namespace,
            spaceId,
            recordId,
            operation: dialog,
            revision,
            version: version?.n,
            ...(erasing && { confirmationName: typedName.current }),
            draft: {
              ...(dialog === "restore" ? (version?.draft ?? draft) : draft),
            },
          })) ?? undefined
        );
      } catch (error) {
        const answer = thrownWrite(error);
        return answer.kind === "refused"
          ? {
              kind: "refused",
              message: refusalText(t, answer) ?? answer.message,
            }
          : "messageKey" in answer
            ? {
                kind: "unknown",
                message: refusalText(t, answer) ?? answer.message,
              }
            : answer;
      }
    });
  }
  const close = (
    open: boolean,
    details?: {
      reason?: string;
      returnValue?: string;
      cancel?: () => void;
    },
  ) => {
    if (open) return;
    if (
      outcome?.kind === "pending" ||
      (erasing &&
        (details?.reason === "action" || details?.returnValue === "confirm"))
    ) {
      details?.cancel?.();
      return;
    }
    onClose();
  };
  const presentation = phone ? "sheet" : "dialog";
  if (erasing) {
    const versionOnly = dialog === "erase-version";
    const proposal = dialog === "erase-proposal";
    const brand = t("brand");
    const eraseVerb = t("web.knowledgeErase.eraseVerb");
    return (
      <ConfirmDialog
        key={dialogKey}
        open
        {...presence}
        container={container}
        presentation={presentation}
        onOpenChange={close}
        variant="type-to-confirm"
        title={t("web.knowledgeErase.eraseTitle")}
        description={
          disabled ? t("web.library.confirm.eraseReadOnly") : undefined
        }
        effectsNote={
          proposal && !erasePreview?.loading
            ? t("web.knowledgeErase.recallProposal", {
                email: emailOffered ? "yes" : "no",
                brand,
              })
            : undefined
        }
        consequences={
          erasePreview?.loading ? (
            <div
              role="status"
              aria-busy="true"
              aria-label={t("web.library.confirm.eraseChecking")}
            >
              <Skeleton />
            </div>
          ) : proposal ? (
            <ProposalEraseEffects items={erasePreview?.items} />
          ) : erasePreview?.items ? (
            <>
              {erasePreview.items.map((line, index) => (
                <p key={`${String(index)}:${line}`}>{line}</p>
              ))}
              {versionOnly && (
                <p>{t("web.library.confirm.eraseCurrentVersionWarning")}</p>
              )}
              {emailOffered && (
                <p>{t("web.library.confirm.eraseEmailWarning", { brand })}</p>
              )}
            </>
          ) : (
            <p>
              {t("web.library.confirm.eraseConsequences", {
                kind:
                  versionOnly && onlyVersion
                    ? "onlyVersion"
                    : versionOnly
                      ? entryRemoved
                        ? "removedVersion"
                        : "version"
                      : "entry",
                email: emailOffered ? "yes" : "no",
                brand,
              })}
            </p>
          )
        }
        notice={erasePreview?.changed ? <PreviewChangedNotice /> : undefined}
        confirmationText={name}
        exactConfirmation
        onValueChange={(value) => {
          typedName.current = value;
        }}
        confirmationLabel={t.rich("web.knowledgeErase.typeToConfirm", {
          name,
          value: (chunks) => <bdi>{chunks}</bdi>,
        })}
        mismatchMessage={t("web.knowledgeErase.mismatchMessage")}
        blockedLabel={eraseVerb}
        confirmLabel={eraseVerb}
        confirmDisabled={cannotSubmit}
        confirmLoading={outcome?.kind === "pending"}
        dismissible={outcome?.kind !== "pending"}
        cancelLabel={
          proposal
            ? t("web.knowledgeErase.keepProposal")
            : versionOnly
              ? t("web.library.confirm.keepVersion")
              : t("web.library.confirm.keepEntry")
        }
        tone="danger"
        onConfirm={() => {
          confirm();
        }}
      >
        <OutcomeLine outcome={outcome} />
      </ConfirmDialog>
    );
  }
  if (dialog === "replace-new-draft") {
    return (
      <ConfirmDialog
        open
        {...presence}
        presentation={presentation}
        onOpenChange={close}
        title={t("web.library.confirm.replaceDraftTitle")}
        description={t("web.library.confirm.replaceDraftDescription", {
          hasTitle: replaceDraftTitle ? "yes" : "no",
          title: replaceDraftTitle ?? "",
        })}
        confirmLabel={t("web.library.confirm.replaceDraftVerb")}
        cancelLabel={t("web.library.confirm.keepSavedDraft")}
        tone="danger"
        onConfirm={() => {
          confirm();
        }}
      />
    );
  }
  if (dialog === "remove" || dialog === "discard") {
    const removing = dialog === "remove";
    return (
      <ConfirmDialog
        open
        {...presence}
        presentation={presentation}
        onOpenChange={close}
        title={
          removing
            ? t("web.library.confirm.removeTitle")
            : t("web.library.confirm.discardTitle")
        }
        description={
          removing
            ? t("web.library.confirm.removeDescription", {
                count: waitingChanges,
                hasAuthors: waitingAuthors.length > 0 ? "yes" : "no",
                authors: waitingAuthors.length
                  ? format.list(
                      waitingAuthors.map((author) => `\u2068${author}\u2069`),
                      "and",
                    )
                  : "",
              })
            : t("web.library.confirm.discardDescription")
        }
        confirmLabel={
          removing
            ? t("web.library.confirm.removeVerb")
            : t("web.library.confirm.discardVerb")
        }
        cancelLabel={
          removing
            ? t("web.library.confirm.keepEntry")
            : t("web.library.confirm.keepEditing")
        }
        tone="danger"
        confirmDisabled={cannotSubmit}
        onConfirm={() => {
          confirm();
        }}
      >
        {removing && (
          <>
            {incoming?.length ? (
              <section
                aria-label={t("web.library.confirm.entriesThatLinkHere")}
              >
                <h3>
                  {t("web.library.confirm.entriesThatLinkHereCount", {
                    count: format.number(incoming.length),
                  })}
                </h3>
                <RowGroup>
                  {incoming.map((item) => (
                    <Row
                      key={item.id}
                      leading={<Icon icon={Link2} />}
                      title={item.title}
                      reason={item.folder}
                    />
                  ))}
                </RowGroup>
              </section>
            ) : (
              <p>{t("web.library.confirm.noOtherLinks")}</p>
            )}
            {base.rule && <p>{t("web.library.confirm.ruleStops")}</p>}
          </>
        )}
        <OutcomeLine outcome={outcome} />
      </ConfirmDialog>
    );
  }

  const restoring = dialog === "restore";
  const target = restoring ? (version?.draft ?? draft) : draft;
  const moving = publishing && !creating && draftChanges(target, base).folder;
  const impact =
    review?.limit ??
    ruleImpact(
      t,
      format,
      ruleLimit.used,
      ruleLimit.max,
      base.rule ? base.body : "",
      target.rule ? target.body : "",
    );
  const normalizedPath = path.trim();
  const collision = Boolean(pathTaken && pathConflict?.(normalizedPath));
  let title = t("web.library.confirm.publishTitle");
  let description: ReactNode = t("web.library.confirm.publishDescription");
  let verb = t("web.library.confirm.publish");
  if (publishing) {
    title = contributor
      ? t("web.library.confirm.askApprovalTitle")
      : t("web.library.confirm.publishTitle");
    description = contributor
      ? t.rich(
          creating
            ? "web.library.confirm.askApprovalNewDescription"
            : "web.library.confirm.askApprovalDescription",
          {
            space: spaceName,
            value: (chunks) => <bdi>{chunks}</bdi>,
          },
        )
      : t("web.library.confirm.publishDescription");
    verb = contributor
      ? t("web.library.confirm.askForApproval")
      : t("web.library.confirm.publish");
  } else if (restoring) {
    title = t("web.library.confirm.restoreTitle");
    description = pathTaken
      ? t("web.library.confirm.restorePathTaken")
      : contributor
        ? t.rich("web.library.confirm.restoreAskDescription", {
            space: spaceName,
            value: (chunks) => <bdi>{chunks}</bdi>,
          })
        : t("web.library.confirm.restoreDescription");
    verb = contributor
      ? t("web.library.confirm.askForApproval")
      : t("web.library.confirm.restore");
  }

  if (review) {
    title = t("web.library.confirm.reviewEdits");
    description = undefined;
    verb = review.verb;
  }

  const removedFiles =
    base.attachments?.filter(
      (file) =>
        !target.attachments?.some(
          (kept) => attachmentKey(kept) === attachmentKey(file),
        ),
    ) ?? [];

  const size = review || !phone ? "answer" : "touch";
  const cancel = (
    <Button
      variant={review || !phone ? "secondary" : "ghost"}
      size={size}
      disabled={sendingPublish}
      onClick={onClose}
    >
      {t("web.library.confirm.cancel")}
    </Button>
  );
  const decide = (
    <ReadFirstButton
      textKey={review?.textKey}
      variant="primary"
      data-decision=""
      size={size}
      loading={sendingPublish}
      loadingLabel={
        publishesDirectly ? t("web.library.confirm.publishing") : undefined
      }
      disabled={
        cannotSubmit ||
        Boolean(impact.restriction) ||
        Boolean(pathTaken && (!normalizedPath || collision))
      }
      type="submit"
      form={formId}
    >
      {verb}
    </ReadFirstButton>
  );
  const action = (
    <>
      {cancel}
      {decide}
    </>
  );
  const details = (
    <form
      noValidate
      id={formId}
      className={css.confirmationForm}
      onClick={(event) => {
        if (
          sendingPublish &&
          isPlainLinkClick(event) &&
          event.target instanceof Element &&
          event.target.closest("a[href]:not([target]):not([download])")
        )
          event.preventDefault();
      }}
      onSubmit={(event) => {
        event.preventDefault();
        if (impact.restriction || (pathTaken && (!normalizedPath || collision)))
          return;
        confirm(normalizedPath || undefined);
      }}
    >
      {publishing && (
        <div className={css.revision}>
          <b>
            <bdi>{target.folder}</bdi> › <bdi>{target.name}</bdi>
          </b>
          {moving && (
            <p>
              {t.rich("web.library.confirm.movesFromTo", {
                from: base.folder,
                to: target.folder,
                fromValue: (chunks) => <bdi>{chunks}</bdi>,
                toValue: (chunks) => <bdi>{chunks}</bdi>,
              })}
            </p>
          )}
        </div>
      )}
      {pathTaken && (
        <Field className={css.rename}>
          <FieldLabel>
            {t.rich("web.library.confirm.newTitleIn", {
              folder: target.folder,
              value: (chunks) => <bdi>{chunks}</bdi>,
            })}
          </FieldLabel>
          <Input
            dir="auto"
            aria-invalid={collision || undefined}
            aria-describedby={collision ? collisionId : undefined}
            value={path}
            onChange={(event) => {
              setPath({ key, path: event.target.value });
            }}
          />
          {collision && (
            <span id={collisionId}>{t("web.library.confirm.titleTaken")}</span>
          )}
        </Field>
      )}
      {review && Boolean(base.rule) !== Boolean(target.rule) && (
        <p>
          {t("web.library.confirm.ruleChange", {
            rule: target.rule ? "becomes" : "stops",
          })}
        </p>
      )}
      {(publishing || (restoring && contributor)) && (
        <DiffView
          path={target.folder}
          title={target.name}
          entries={entryLinks}
          header="legend"
          surface="embedded"
          context={
            base.rule ||
            target.rule ||
            (review && shownWhole(base.body, target.body))
              ? "full"
              : "folded"
          }
          changes={[
            {
              byline: null,
              fields:
                review && !creating && base.name !== target.name
                  ? [
                      {
                        label: t("web.library.editor.fieldTitle"),
                        before: base.name,
                        after: target.name,
                      },
                    ]
                  : undefined,
              summary:
                base.summary !== target.summary
                  ? { before: base.summary, after: target.summary }
                  : undefined,
              body: { before: base.body, after: target.body },
            },
          ]}
        />
      )}
      {review && <TextEnd textKey={review.textKey} />}
      {(review?.limit || ruleLimit.max > 0) && (base.rule || target.rule) && (
        <p dir="auto">{impact.text}</p>
      )}
      {review?.limit?.restriction && (
        <Notice tone="warning" role="status">
          {review.limit.restriction}
        </Notice>
      )}
      {(target.attachmentFile || removedFiles.length > 0) && (
        <div className={css.fileChanges}>
          {target.attachmentFile && (
            <p>
              {t.rich("web.library.confirm.attaches", {
                name: target.attachmentFile.name,
                file: (chunks) => <bdi dir="ltr">{chunks}</bdi>,
              })}
            </p>
          )}
          {removedFiles.map((file) => (
            <p key={attachmentKey(file)}>
              {t.rich("web.library.confirm.removes", {
                name: file.name,
                file: (chunks) => <bdi dir="ltr">{chunks}</bdi>,
              })}
            </p>
          ))}
        </div>
      )}
      {contributor && (
        <EntryFold title={t("web.library.confirm.previewAsApproved")}>
          <MarkdownView
            markdown={target.body}
            entries={entryLinks}
            variant="review"
          />
        </EntryFold>
      )}
      <OutcomeLine
        outcome={outcome}
        action={publishing ? (publish?.action ?? refusalAction) : undefined}
      />
    </form>
  );

  return (
    <Modal
      open={presence?.open ?? true}
      onOpenChangeComplete={presence?.onOpenChangeComplete}
      phone={phone}
      size="form"
      scrollBody
      question
      hideClose
      title={title}
      description={description}
      action={action}
      onClose={sendingPublish ? undefined : onClose}
    >
      {details}
    </Modal>
  );
}
