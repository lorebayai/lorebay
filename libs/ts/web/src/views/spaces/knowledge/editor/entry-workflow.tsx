"use client";

import { isReleased } from "../../../../capabilities";
import {
  FrameWebBase,
  PhoneWorkspaceFooter,
} from "../../../../shell/app-frame";
import { AddressStateView } from "../../../../shell/not-found/address-state-view";
import {
  allowedRouteHref,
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
import { thrownWrite } from "../../../../shell/action-result";

import { Button } from "@lorebay/ui/button";
import { ConfirmDialog } from "@lorebay/ui/confirm-dialog";
import { DiffView } from "@lorebay/ui/diff-view";
import { Field, FieldLabel } from "@lorebay/ui/field";
import { FullScreenView } from "@lorebay/ui/full-screen-view";
import { IconButton } from "@lorebay/ui/icon-button";
import { Menu, MenuContent, MenuItem, MenuTrigger } from "@lorebay/ui/menu";
import { Icon } from "@lorebay/ui/icon";
import { Input } from "@lorebay/ui/input";
import { MarkdownView } from "@lorebay/ui/markdown-view";
import { OutcomeLine } from "@lorebay/ui/outcome-line";
import {
  Agent,
  Dock,
  Face,
  Modal,
  Row,
  RowGroup,
} from "@lorebay/ui/space-list";
import {
  ArrowLeft,
  ChevronDown,
  Ellipsis,
  FileText,
  Link2,
  X,
} from "lucide-react";
import {
  useContext,
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";
import type { Entry, KnowledgeFolderOption } from "../library/model";
import {
  hasDraftChanges,
  ruleImpact,
  type Draft,
  type EntryParts,
} from "./entry-draft";
import { EntryEditor } from "./entry-editor";
import css from "./entry-workflow.module.css";

export interface EntryVersion {
  n: number;
  draft?: Draft;
  person: string;
  date: string;
  kind:
    | "approved"
    | "written"
    | "relayed"
    | "relayed-taken-back"
    | "removed"
    | "restored"
    | "voided"
    | "erased";
  from?: number;
  /** Who wrote an approved version; unset when no one did. */
  writer?: { name: string; forWhom?: string };
  /** How an approval was given, such as "on the web"; unset when unknown. */
  channel?: string;
  ownParty?: string;
  relayedBy?: string;
  reply?: string;
}

export type EntryDialog =
  | "publish"
  | "discard"
  | "remove"
  | "restore"
  | "not-me"
  | "erase"
  | "erase-version"
  | "erase-proposal";

function versionWords(revision: EntryVersion) {
  switch (revision.kind) {
    case "relayed":
    case "relayed-taken-back": {
      const approval = revision.relayedBy
        ? `Approved in chat · relayed by ${revision.relayedBy}`
        : "Approved in chat";
      return revision.kind === "relayed-taken-back"
        ? `${approval} · taken back by ${revision.person} (Not me)`
        : approval;
    }
    case "removed":
      return "Removed";
    case "restored":
      return `Restored by ${revision.person} from v${String(revision.from)}`;
    case "voided":
      return `v${String(revision.from)} taken back by ${revision.person} (Not me)`;
    case "erased":
      return `Erased by ${revision.person}`;
    case "written":
      return "Written";
    default:
      return approvedWords(revision);
  }
}

function approvedWords({ channel, writer }: EntryVersion) {
  const approval = channel ? `Approved ${channel}` : "Approved";
  if (!writer) return approval;
  const forWhom = writer.forWhom ? ` for ${writer.forWhom}` : "";
  return `${approval} · Written by ${writer.name}${forWhom}`;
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
  if (!version?.draft || version.kind === "erased") return undefined;
  const restore =
    canRestore && (version.n !== currentVersion || version.kind === "removed");
  const takeBack = canVoid(version);
  return restore || takeBack ? { restore, takeBack } : undefined;
}

export type EntryHistoryActionsProps = {
  phone: boolean;
  restore?: boolean;
  takeBack?: boolean;
  asProposal: boolean;
  disabled?: boolean;
  onDialog: (dialog: EntryDialog) => void;
};

export function EntryHistoryActions({
  phone,
  restore,
  takeBack,
  asProposal,
  disabled,
  onDialog,
}: EntryHistoryActionsProps) {
  if (!restore && !takeBack) return null;
  const size = phone ? "touch" : "lg";
  const className = phone ? css.historyTouchAction : undefined;
  const actions = (
    <>
      {restore && (
        <Button
          className={className}
          size={size}
          variant={asProposal ? "secondary" : "primary"}
          disabled={disabled}
          onClick={() => {
            onDialog("restore");
          }}
        >
          {asProposal ? "Propose restore" : "Restore"}
        </Button>
      )}
      {takeBack && (
        <Button
          className={className}
          size={size}
          variant="secondary"
          disabled={disabled}
          onClick={() => {
            onDialog("not-me");
          }}
        >
          Not me
        </Button>
      )}
    </>
  );
  return phone ? (
    <PhoneWorkspaceFooter>
      <div
        className={css.phoneDock}
        role="group"
        aria-label="Knowledge history actions"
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
  versions: readonly EntryVersion[];
  selected: number;
  phone: boolean;
  canRestore: boolean;
  asProposal: boolean;
  canErase: boolean;
  eraseDisabled?: boolean;
  canVoid: (version: EntryVersion) => boolean;
  disabled?: boolean;
  onSelect: (n: number) => void;
  onBack: () => void;
  onDialog: (dialog: EntryDialog) => void;
};

export function EntryHistory({
  entry,
  versions,
  selected,
  phone,
  canRestore,
  asProposal,
  canErase,
  eraseDisabled,
  canVoid,
  disabled,
  onSelect,
  onBack,
  onDialog,
  ...scope
}: EntryHistoryProps) {
  const frameBase = useContext(FrameWebBase);
  const webBase = scope.webBase ?? frameBase;
  if (!entry.id || !knowledgeAddress({ ...scope, webBase }))
    return <AddressStateView state="unknown" phone={phone} onBack={onBack} />;
  const canWrite = scope.navigation.permissions?.has("write_content") === true;
  const chosen = versions.find(({ n }) => n === selected) ?? versions[0];
  const chosenDraft = chosen?.kind === "erased" ? undefined : chosen?.draft;
  const current = versions.find(({ kind }) => kind !== "erased");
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
  const size = phone ? "touch" : "lg";
  const rows = (
    <RowGroup>
      {versions.map((item) => (
        <Row
          key={item.n}
          leading={<Icon icon={FileText} />}
          title={`v${String(item.n)}`}
          reason={
            <span className={css.versionReason}>
              {versionWords(item)} · {item.date}
            </span>
          }
          status={
            item.kind === "removed"
              ? "Removed"
              : item.kind === "erased"
                ? "Erased"
                : item.n === current?.n
                  ? "Current"
                  : undefined
          }
          selected={item.n === chosen?.n}
          onOpen={() => {
            onSelect(item.n);
          }}
        />
      ))}
    </RowGroup>
  );
  return (
    <section
      className={css.page}
      data-workflow="history"
      data-phone={phone || undefined}
    >
      {!entry.removed && (
        <Button
          className={css.historyBack}
          variant="ghost"
          size={size}
          leadingIcon={ArrowLeft}
          onClick={onBack}
        >
          Back to entry
        </Button>
      )}
      {(phone || entry.removed) && (
        <div className={css.historyHeading}>
          {phone && (
            <h2 className={css.historyTitle}>
              {entry.removed ? "Removed entry" : "History"}
            </h2>
          )}
          {entry.removed && (
            <p className={css.byline}>
              Removed by <Face name={entry.removed.name} /> {entry.removed.name}{" "}
              <span>{entry.removed.date}</span>
            </p>
          )}
        </div>
      )}
      <div className={css.history}>
        {phone ? (
          <EntryFold
            title={`Version ${String(chosen?.n ?? selected)} of ${String(versions.length)}`}
          >
            {rows}
          </EntryFold>
        ) : (
          rows
        )}
        {chosen && (
          <section
            className={css.historyPaper}
            aria-label={`Version ${String(chosen.n)} details`}
          >
            <div className={css.versionByline}>
              <div className={css.versionIdentity}>
                <Face name={chosen.person} />
                <div>
                  <strong>{chosen.person}</strong>
                  <p>
                    v{chosen.n} · {versionWords(chosen)} ·{" "}
                    <span>{chosen.date}</span>
                  </p>
                </div>
              </div>
              <div className={css.versionControls}>
                {!phone && (
                  <EntryHistoryActions
                    {...historyActionsFor(
                      chosen,
                      current?.n,
                      canRestore && canWrite,
                      (version) => canWrite && canVoid(version),
                    )}
                    phone={false}
                    {...{ asProposal, disabled, onDialog }}
                  />
                )}
                {canWrite && canErase && chosenDraft && (
                  <Menu presentation={phone ? "sheet" : "popover"}>
                    <MenuTrigger
                      render={
                        <IconButton icon={Ellipsis} label="Version actions" />
                      }
                    />
                    <MenuContent>
                      <MenuItem
                        disabled={eraseDisabled}
                        onSelect={() => {
                          onDialog("erase-version");
                        }}
                      >
                        Erase version for good
                      </MenuItem>
                    </MenuContent>
                  </Menu>
                )}
              </div>
            </div>
            {chosen.kind !== "erased" && chosen.ownParty && (
              <p>{chosen.ownParty}</p>
            )}
            {(chosen.kind === "relayed" ||
              chosen.kind === "relayed-taken-back") &&
              chosen.relayedBy &&
              chosen.reply && (
                <div className={css.relayProof}>
                  <Agent
                    name={chosen.relayedBy}
                    label
                    suffix={
                      relayTool
                        ? `relayed the reply from ${relayTool}.`
                        : "relayed the reply."
                    }
                  />
                  <q>{chosen.reply}</q>
                </div>
              )}
            {chosenDraft &&
              (chosen.kind === "removed" ? (
                <p>
                  This entry left {chosenDraft.folder}. Its History is still
                  here.
                </p>
              ) : prior?.draft ? (
                <DiffView
                  path={chosenDraft.folder}
                  title={chosenDraft.name}
                  header="legend"
                  surface="embedded"
                  changes={[
                    {
                      byline: null,
                      summary: {
                        before: prior.draft.summary,
                        after: chosenDraft.summary,
                      },
                      body: {
                        before: prior.draft.body,
                        after: chosenDraft.body,
                      },
                    },
                  ]}
                />
              ) : (
                <MarkdownView markdown={chosenDraft.body} />
              ))}
          </section>
        )}
      </div>
    </section>
  );
}

export type EntryEditorPageProps = SceneNavigation & {
  phone: boolean;
  formId: string;
  spaceName: string;
  base: Draft;
  draft: Draft;
  entries: readonly Entry[];
  folders: readonly (string | KnowledgeFolderOption)[];
  creating: boolean;
  canSetReviewDate: boolean;
  canMarkRule?: boolean;
  impact: ReturnType<typeof ruleImpact>;
  today: string;
  removedSecrets?: number;
  conflict?: { latest: EntryParts; who?: string; date: string };
  onResolveConflict?: (keep: boolean) => void;
  onUpdate: (draft: Draft) => void;
  folderOf: (id: string) => string;
  entryHref: (id: string) => string | undefined;
  actions?: ReactNode;
  overlay?: ReactNode;
  spaceBanner?: ReactNode;
  onBack: () => void;
  onDialog: (dialog: EntryDialog) => void;
};

export function EntryEditorPage({
  phone,
  formId,
  spaceName,
  base,
  draft,
  entries,
  folders,
  creating,
  canSetReviewDate,
  canMarkRule = true,
  impact,
  today,
  removedSecrets,
  conflict,
  onResolveConflict,
  onUpdate,
  folderOf,
  entryHref,
  actions,
  overlay,
  spaceBanner,
  onBack,
  onDialog,
  ...scope
}: EntryEditorPageProps) {
  const frameBase = useContext(FrameWebBase);
  const webBase = scope.webBase ?? frameBase;
  const { navigation, spaceId } = scope;
  if (
    !knowledgeAddress({ ...scope, webBase }) ||
    !navigation.permissions?.has("write_content")
  )
    return <AddressStateView state="unknown" phone={phone} />;
  const editor = (
    <EntryEditor
      draft={draft}
      spaceName={spaceName}
      initial={base}
      update={onUpdate}
      entries={entries}
      availableFolders={folders}
      folderOf={folderOf}
      phone={phone}
      canAttach={isReleased("web_uploads", navigation.released)}
      impact={impact}
      creating={creating}
      formId={formId}
      canSetReviewDate={canSetReviewDate}
      canMarkRule={canMarkRule}
      removedSecrets={removedSecrets}
      conflict={conflict}
      onResolveConflict={onResolveConflict}
      today={today}
      entryHref={(id) =>
        allowedRouteHref(webBase, navigation, entryHref(id), "knowledge", {
          spaceId,
        })
      }
      onConfirm={() => {
        onDialog("publish");
      }}
    />
  );
  if (phone)
    return (
      <FullScreenView
        active
        title={creating ? "New entry" : base.name}
        closeAction={
          <IconButton
            icon={ArrowLeft}
            label="Back"
            size="touch"
            onClick={onBack}
          />
        }
        actionLayout="stack"
        actions={actions}
        onDismiss={onBack}
      >
        {spaceBanner}
        {editor}
        {overlay}
      </FullScreenView>
    );
  return (
    <section className={css.page} data-workflow="editor">
      {spaceBanner}
      <div className={css.editor}>{editor}</div>
      {actions}
    </section>
  );
}

export type EntryEditorActionsProps = {
  phone: boolean;
  formId: string;
  base: Draft;
  draft: Draft;
  contributor: boolean;
  restriction?: string;
  conflict?: boolean;
  onClose: (dirty: boolean) => void;
};

export function EntryEditorActions({
  phone,
  formId,
  base,
  draft,
  contributor,
  restriction,
  conflict,
  onClose,
}: EntryEditorActionsProps) {
  const dirty = hasDraftChanges(draft, base);
  const size = "lg";
  const cancel = (
    <Button
      variant={phone ? "secondary" : "ghost"}
      size={size}
      onClick={() => {
        onClose(dirty);
      }}
    >
      Cancel
    </Button>
  );
  const publish = (
    <Button
      variant="primary"
      size={size}
      type="submit"
      form={formId}
      disabled={!dirty || Boolean(restriction) || Boolean(conflict)}
    >
      {contributor ? "Ask for approval" : "Publish"}
    </Button>
  );
  const reason = restriction && (
    <p role="status" className={css.restriction}>
      {restriction}
    </p>
  );
  if (phone) {
    return (
      <>
        {reason}
        {publish}
        {cancel}
      </>
    );
  }
  return (
    <footer className={css.actions}>
      {publish}
      {cancel}
      {reason}
    </footer>
  );
}

export type EntryConfirmationProps = SceneNavigation & {
  presence?: ConfirmationPresence;
  dialog: EntryDialog;
  name: string;
  base: Draft;
  draft: Draft;
  version: EntryVersion | undefined;
  phone: boolean;
  disabled?: boolean;
  /** Current Owner authority to erase this record. */
  canErase?: boolean;
  contributor: boolean;
  pathTaken?: boolean;
  pathConflict?: (name: string) => boolean;
  relayedHasLater?: boolean;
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
      draft: Readonly<Draft>;
    },
  ) => GoalDecisionResult | Promise<GoalDecisionResult>;
  incoming?: readonly { id: string; title: string; folder: string }[];
  container?: HTMLElement;
};

export function EntryConfirmation({
  presence,
  dialog,
  name,
  base,
  draft,
  version,
  phone,
  disabled,
  canErase,
  contributor,
  pathTaken,
  pathConflict,
  relayedHasLater,
  ruleLimit,
  onClose,
  onConfirm,
  incoming,
  container,
  recordId,
  revision,
  ...scope
}: EntryConfirmationProps) {
  const frameBase = useContext(FrameWebBase);
  const webBase = scope.webBase ?? frameBase;
  const { namespace, spaceId, navigation } = scope;
  const key = viewStateKey(
    sceneScopeKey(scope, recordId),
    dialog,
    revision,
    version?.n,
  );
  const submission = useGoalDecisionSubmission(key);
  const formId = useId();
  const collisionId = useId();
  const [renaming, setPath] = useState<{ key: string; path: string }>();
  const path = renaming?.key === key ? renaming.path : "";
  const erasing =
    dialog === "erase" ||
    dialog === "erase-version" ||
    dialog === "erase-proposal";
  const versionAction =
    dialog === "erase-version" || dialog === "restore" || dialog === "not-me";
  const allowed =
    (dialog === "discard" ||
      navigation.permissions?.has("write_content") === true) &&
    (!erasing || canErase === true) &&
    (!versionAction || version?.kind !== "erased") &&
    (dialog !== "erase-version" || !!version);
  const cannotSubmit =
    !allowed || disabled || submission.pending || presence?.open === false;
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
    submission.submit(async () => {
      try {
        return (
          (await onConfirm(nextPath, {
            namespace,
            spaceId,
            recordId,
            operation: dialog,
            revision,
            version: version?.n,
            draft: {
              ...(dialog === "restore" ? (version?.draft ?? draft) : draft),
            },
          })) ?? undefined
        );
      } catch (error) {
        return thrownWrite(error);
      }
    });
  }
  const outcome = submission.outcome;
  const close = (open: boolean) => {
    if (!open) onClose();
  };
  const presentation = phone ? "sheet" : "dialog";
  if (erasing) {
    const versionOnly = dialog === "erase-version";
    const proposal = dialog === "erase-proposal";
    return (
      <ConfirmDialog
        key={key}
        open
        {...presence}
        container={container}
        presentation={presentation}
        onOpenChange={close}
        variant="type-to-confirm"
        title="Erase for good?"
        description={
          disabled
            ? "This entry is read-only."
            : proposal
              ? "Lorebay erases the proposal’s text, rationale and difference. Its decision record stays."
              : undefined
        }
        consequences={
          <p>
            {versionOnly
              ? "This version’s text and difference are erased. The newest remaining version stays in force."
              : !proposal &&
                "This entry, every version, History, its proposals and the copies Lorebay gives people and serves to agents are erased."}{" "}
            What agents hold in their own tools and email Lorebay already sent
            can’t be recalled.
          </p>
        }
        confirmationText={name}
        exactConfirmation
        confirmationLabel={`Type ${name} to confirm`}
        mismatchMessage="Enter the entry’s name as shown."
        blockedLabel="Erase for good"
        confirmLabel="Erase for good"
        confirmDisabled={cannotSubmit}
        cancelLabel={
          proposal
            ? "Keep proposal"
            : versionOnly
              ? "Keep version"
              : "Keep entry"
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
  if (dialog === "remove" || dialog === "discard") {
    const removing = dialog === "remove";
    return (
      <ConfirmDialog
        open
        {...presence}
        presentation={presentation}
        onOpenChange={close}
        title={removing ? "Remove this entry?" : "Discard unsaved changes?"}
        description={
          removing
            ? "The entry leaves Knowledge. Its History stays at this address."
            : "Your edits have not been saved."
        }
        confirmLabel={removing ? "Remove" : "Discard changes"}
        cancelLabel={removing ? "Keep entry" : "Keep editing"}
        tone="danger"
        confirmDisabled={cannotSubmit}
        onConfirm={() => {
          confirm();
        }}
      >
        {removing && (
          <>
            {incoming?.length ? (
              <section aria-label="Links that will break">
                <h3>Links that will break · {incoming.length}</h3>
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
              <p>No other entry links to this one.</p>
            )}
            {base.rule && (
              <p>Agents stop getting this Rule at session start.</p>
            )}
          </>
        )}
        <OutcomeLine outcome={outcome} />
      </ConfirmDialog>
    );
  }

  const publishing = dialog === "publish";
  const restoring = dialog === "restore";
  const takingBack = dialog === "not-me";
  const target = restoring ? (version?.draft ?? draft) : draft;
  const impact = ruleImpact(
    ruleLimit.used,
    ruleLimit.max,
    base.rule ? base.body : "",
    target.rule ? target.body : "",
  );
  const normalizedPath = path.trim();
  const collision = Boolean(pathTaken && pathConflict?.(normalizedPath));
  let title = "Take back this approval?";
  let description = relayedHasLater
    ? "The current version stays in place. A proposal to reverse this change waits for you."
    : `Restores v${String((version?.n ?? 2) - 1)} and reopens the change for you to review.`;
  let verb = "Not me";
  if (publishing) {
    title = contributor ? "Ask for approval?" : "Publish this change?";
    description = contributor
      ? "A space lead gets the change in their Inbox. Readers keep the current version until it’s approved."
      : "The new version is current as soon as you publish. Agents get it on their next read.";
    verb = contributor ? "Ask for approval" : "Publish";
  } else if (restoring) {
    title = "Restore this version?";
    description = pathTaken
      ? "This entry’s path is taken. Choose a new name in its folder."
      : contributor
        ? "A lead gets the restore in their Inbox. Readers keep the current version until it’s approved."
        : "This makes a new current version. The versions that followed it stay in History.";
    verb = contributor ? "Ask for approval" : "Restore";
  }

  const size = phone ? "touch" : "lg";
  const cancel = (
    <Button variant="ghost" size={size} onClick={onClose}>
      Cancel
    </Button>
  );
  const decide = (
    <Button
      variant={takingBack ? "secondary" : "primary"}
      data-decision=""
      size={size}
      disabled={
        cannotSubmit ||
        (!takingBack && Boolean(impact.restriction)) ||
        Boolean(pathTaken && (!normalizedPath || collision))
      }
      type="submit"
      form={formId}
    >
      {verb}
    </Button>
  );
  const action = phone ? (
    <>
      {cancel}
      {decide}
    </>
  ) : (
    <>
      {decide}
      {cancel}
    </>
  );
  const details = (
    <form
      id={formId}
      className={css.confirmationForm}
      onSubmit={(event) => {
        event.preventDefault();
        if (
          (!takingBack && impact.restriction) ||
          (pathTaken && (!normalizedPath || collision))
        )
          return;
        confirm(normalizedPath || undefined);
      }}
    >
      {publishing && (
        <div className={css.revision}>
          <b>
            {target.folder} › {target.name}
          </b>
          <p dir="auto">{target.summary}</p>
        </div>
      )}
      {takingBack && version?.relayedBy && version.reply && (
        <p className={css.byline}>
          <Agent name={version.relayedBy} label />
          <q>{version.reply}</q>
        </p>
      )}
      {pathTaken && (
        <Field className={css.rename}>
          <FieldLabel>New title in {target.folder}</FieldLabel>
          <Input
            aria-invalid={collision || undefined}
            aria-describedby={collision ? collisionId : undefined}
            value={path}
            onChange={(event) => {
              setPath({ key, path: event.target.value });
            }}
          />
          {collision && <span id={collisionId}>This path is taken.</span>}
        </Field>
      )}
      {(publishing || (restoring && contributor)) && (
        <DiffView
          path={target.folder}
          title={target.name}
          header="legend"
          surface="embedded"
          context={base.rule || target.rule ? "full" : "folded"}
          changes={[
            {
              byline: null,
              summary:
                base.summary !== target.summary
                  ? { before: base.summary, after: target.summary }
                  : undefined,
              body: { before: base.body, after: target.body },
            },
          ]}
        />
      )}
      {!takingBack && ruleLimit.max > 0 && (base.rule || target.rule) && (
        <p dir="auto">{impact.text}</p>
      )}
      {!takingBack && target.attachment && <p>Attaches {target.attachment}</p>}
      {!takingBack && contributor && (
        <EntryFold title="Preview as approved">
          <MarkdownView markdown={target.body} />
        </EntryFold>
      )}
      <OutcomeLine outcome={outcome} />
    </form>
  );

  return phone ? (
    <Modal
      phone
      scrollBody
      title={title}
      description={description}
      action={action}
      onClose={onClose}
    >
      {details}
    </Modal>
  ) : (
    <InlineConfirmation
      title={title}
      description={description}
      action={action}
      onClose={onClose}
    >
      {details}
    </InlineConfirmation>
  );
}

function InlineConfirmation({
  title,
  description,
  action,
  onClose,
  children,
}: {
  title: string;
  description: string;
  action: ReactNode;
  onClose: () => void;
  children: ReactNode;
}) {
  const id = useId();
  const heading = useRef<HTMLHeadingElement>(null);
  useLayoutEffect(() => {
    heading.current?.focus({ preventScroll: true });
  }, []);
  return (
    <section
      className={css.confirmation}
      aria-labelledby={id}
      onKeyDown={(event) => {
        if (event.key === "Escape" && !event.defaultPrevented) {
          event.stopPropagation();
          onClose();
        }
      }}
    >
      <div className={css.confirmationHead}>
        <h3 id={id} tabIndex={-1} ref={heading}>
          {title}
        </h3>
        <IconButton label="Close" icon={X} onClick={onClose} />
      </div>
      <p>{description}</p>
      {children}
      <div className={css.confirmationActions}>{action}</div>
    </section>
  );
}
