"use client";

import { useTranslations } from "#translator";
import { useFormats } from "@lorebay/ui/format";
import { Button } from "@lorebay/ui/button";
import { isTextRead, ReadFirstButton, TextEnd } from "@lorebay/ui/read-first";
import { CapabilityLine } from "@lorebay/ui/capability-line";
import { ConfirmDialog } from "@lorebay/ui/confirm-dialog";
import { Delayed } from "@lorebay/ui/delayed";
import { PlainTextDiff } from "@lorebay/ui/diff-view";
import {
  Field,
  FieldDescription,
  FieldError,
  FieldLabel,
} from "@lorebay/ui/field";
import { IconButton } from "@lorebay/ui/icon-button";
import { Menu, MenuContent, MenuItem, MenuTrigger } from "@lorebay/ui/menu";
import { OutcomeLine, OutcomeRefresh } from "@lorebay/ui/outcome-line";
import {
  SidePanel,
  SidePanelActions,
  useSidePanelPhone,
} from "@lorebay/ui/side-panel";
import { Skeleton } from "@lorebay/ui/skeleton";
import { Textarea } from "@lorebay/ui/textarea";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import { Ellipsis } from "lucide-react";
import {
  useCallback,
  useContext,
  useEffect,
  useRef,
  useState,
  type RefObject,
} from "react";
import {
  clearBackTarget,
  leaveBackStep,
  useBackStep,
} from "../../../../shell/back-step";
import { HoldMove, RegisterLeaveGuard } from "../../../../shell/hold-move";
import type { OverlayLifecycle } from "../../../../shell/overlay-presence";
import { OverlayPresence } from "../../../../shell/overlay-presence";
import {
  characterCount,
  hasText,
  normalizeText,
  personalContextLimit,
  textProblem,
  type PersonalContextAccess,
  type PersonalContextDocument,
  type PersonalContextRemoval,
  type PersonalContextShare,
  type PersonalContextSharePreview,
  type PersonalContextSource,
} from "./personal-context-model";
import {
  PanelStep,
  PlainText,
  Removals,
  SaveDisclosure,
  StepOutcome,
  WriterLine,
  type LinkToAgents,
} from "./personal-context-parts";
import { personalProposalReadKey } from "../../requests/read-first-keys";
import {
  usePersonalContextSession,
  type PersonalContextSession,
} from "./personal-context-session";
import { SentStep, SharePreview, ShareStep } from "./personal-context-share";
import css from "./personal-context.module.css";

export type PersonalContextProps = {
  /** Names the signed-in session. A change closes the panel and drops its text. */
  sessionKey: string;
  source: PersonalContextSource;
  access: PersonalContextAccess;
  /** A fixed reference time in milliseconds. */
  now?: number;
};

function Loading() {
  const t = useTranslations();
  return (
    <div role="status" aria-label={t("web.library.personalContext.loading")}>
      <Delayed className={css.loading}>
        <Skeleton />
        <Skeleton shape="block" />
      </Delayed>
    </div>
  );
}

function ReadStep({
  session,
  access,
  agents,
  removed,
  moved,
  confirming,
  now,
  headingRef,
  deleteButtonRef,
  retryButtonRef,
  onEdit,
  onShare,
  onDelete,
  onApprove,
  onDecline,
}: {
  session: PersonalContextSession;
  access: PersonalContextAccess;
  agents: LinkToAgents;
  removed: readonly PersonalContextRemoval[];
  moved: boolean;
  confirming: boolean;
  now?: number;
  headingRef: RefObject<HTMLHeadingElement | null>;
  deleteButtonRef: RefObject<HTMLButtonElement | null>;
  retryButtonRef: RefObject<HTMLButtonElement | null>;
  onEdit: () => void;
  onShare: () => void;
  onDelete: () => void;
  onApprove: () => void;
  onDecline: () => void;
}) {
  const t = useTranslations();
  const { document, readFailure, pending, readAgain } = session;
  const retryBox = useRef<HTMLDivElement>(null);
  const retried = useRef(false);
  const hadDocument = useRef(Boolean(document));

  useEffect(() => {
    if (document) hadDocument.current = true;
  }, [document]);

  useEffect(() => {
    if (!readFailure) return;
    const replacedText = hadDocument.current;
    hadDocument.current = false;
    if (moved || retried.current || replacedText) {
      retried.current = false;
      const button = retryBox.current?.querySelector("button") ?? null;
      retryButtonRef.current = button;
      button?.focus({ preventScroll: true });
    }
  }, [moved, readFailure, retryButtonRef]);

  useEffect(() => {
    if (!document || !retried.current) return;
    retried.current = false;
    headingRef.current?.focus({ preventScroll: true });
  }, [document, headingRef]);

  const hasProposal = Boolean(document?.proposal);
  const hadProposal = useRef(hasProposal);
  useEffect(() => {
    // Move focus to the section heading if a pending suggestion vanishes before an action bar refocuses.
    if (hadProposal.current && !hasProposal && !confirming) {
      headingRef.current?.focus({ preventScroll: true });
    }
    hadProposal.current = hasProposal;
  }, [confirming, hasProposal, headingRef]);

  const writes = access.kind === "write";
  const proposalKey = document?.proposal
    ? personalProposalReadKey(
        document.revision,
        document.proposal.id,
        document.proposal.text,
      )
    : undefined;
  return (
    <PanelStep
      title={t("web.library.personalContext.currentText")}
      titleHidden={!hasProposal}
      moved={moved && !readFailure}
      headingRef={headingRef}
    >
      {readFailure ? (
        <div
          ref={(element) => {
            retryBox.current = element;
            retryButtonRef.current = element?.querySelector("button") ?? null;
          }}
        >
          <OutcomeLine
            outcome={readFailure}
            onRetry={() => {
              retried.current = true;
              headingRef.current?.focus({ preventScroll: true });
              readAgain();
            }}
          />
        </div>
      ) : !document ? (
        <Loading />
      ) : (
        <>
          <Removals removed={removed} />
          {document.text === null ? (
            <p className={css.empty}>
              {t("web.library.personalContext.empty")}
            </p>
          ) : (
            <>
              {document.writer && document.updatedAt && (
                <WriterLine
                  writer={document.writer}
                  at={document.updatedAt}
                  approvedBy={document.approvedBy?.name}
                  now={now}
                />
              )}
              {document.proposal ? (
                <PlainText>
                  <PlainTextDiff
                    before={document.text}
                    after={document.proposal.text}
                    side="before"
                  />
                </PlainText>
              ) : (
                <PlainText>{document.text}</PlainText>
              )}
            </>
          )}
          {document.proposal && (
            <div className={css.proposal}>
              <h3>{t("web.library.personalContext.proposedText")}</h3>
              <WriterLine
                writer={document.proposal.writer}
                at={document.proposal.createdAt}
                now={now}
              />
              {document.text === null ? (
                <PlainText>{document.proposal.text}</PlainText>
              ) : (
                <PlainText>
                  <PlainTextDiff
                    before={document.text}
                    after={document.proposal.text}
                    side="after"
                  />
                </PlainText>
              )}
              {proposalKey && <TextEnd textKey={proposalKey} />}
            </div>
          )}
          {writes && document.proposal && (
            <SaveDisclosure approveLead agents={agents} />
          )}
          {access.kind !== "write" && (
            <CapabilityLine cause="read-only">{access.reason}</CapabilityLine>
          )}
          {!confirming && (
            <StepOutcome
              session={session}
              onReadAgain={() => {
                retried.current = true;
                headingRef.current?.focus({ preventScroll: true });
                readAgain();
              }}
            />
          )}
          {(writes || access.kind === "clear") &&
            (document.proposal ? (
              <SidePanelActions
                onPhone="inline"
                other={
                  <Button
                    size="page-action"
                    disabled={Boolean(pending) && pending !== "decline"}
                    loading={pending === "decline"}
                    onClick={onDecline}
                  >
                    {t("web.library.personalContext.decline")}
                  </Button>
                }
                main={
                  writes ? (
                    <ReadFirstButton
                      textKey={proposalKey}
                      size="page-action"
                      variant="primary"
                      disabled={Boolean(pending) && pending !== "approve"}
                      loading={pending === "approve"}
                      onClick={() => {
                        if (!isTextRead(proposalKey)) return;
                        onApprove();
                      }}
                    >
                      {t("web.library.personalContext.approve")}
                    </ReadFirstButton>
                  ) : undefined
                }
              />
            ) : writes && document.text !== null ? (
              <SidePanelActions
                other={
                  <Button
                    size="page-action"
                    variant="secondary"
                    disabled={Boolean(pending)}
                    onClick={onShare}
                  >
                    {t("web.library.personalContext.proposeToKnowledge")}
                  </Button>
                }
                main={
                  <Button
                    size="page-action"
                    variant="primary"
                    disabled={Boolean(pending)}
                    onClick={onEdit}
                  >
                    {t("web.library.personalContext.edit")}
                  </Button>
                }
              />
            ) : writes ? (
              <SidePanelActions
                main={
                  <Button
                    size="page-action"
                    variant="primary"
                    disabled={Boolean(pending)}
                    onClick={onEdit}
                  >
                    {t("web.library.personalContext.add")}
                  </Button>
                }
              />
            ) : document.text !== null ? (
              <SidePanelActions
                other={
                  <Button
                    ref={deleteButtonRef}
                    size="page-action"
                    variant="secondary"
                    disabled={Boolean(pending) && pending !== "preview-delete"}
                    loading={pending === "preview-delete"}
                    onClick={onDelete}
                  >
                    {t("web.library.personalContext.delete")}
                  </Button>
                }
              />
            ) : null)}
        </>
      )}
    </PanelStep>
  );
}

function EditStep({
  session,
  source,
  access,
  start,
  agents,
  onDirtyChange,
  onDone,
  onCancel,
}: {
  session: PersonalContextSession;
  source: PersonalContextSource;
  access: PersonalContextAccess;
  start: PersonalContextDocument;
  agents: LinkToAgents;
  onDirtyChange: (dirty: boolean) => void;
  onDone: (removed: readonly PersonalContextRemoval[]) => void;
  onCancel: () => void;
}) {
  const t = useTranslations();
  const format = useFormats();
  const [draft, setDraft] = useState(start.text ?? "");
  const heading = useRef<HTMLHeadingElement>(null);
  const latestHeading = useRef<HTMLHeadingElement>(null);
  const field = useRef<HTMLTextAreaElement>(null);
  const attempted = useRef<{ revision: string; text: string } | undefined>(
    undefined,
  );
  const { document, pending, run, readAgain } = session;
  const current = document ?? start;
  const changed = current.revision !== start.revision;
  const count = characterCount(draft);
  const blank = !hasText(draft);
  const excess = count - personalContextLimit;
  const unavailable = blank || excess > 0;
  const problem = excess > 0 ? textProblem(t, format, draft) : undefined;
  const saveLabel = blank
    ? t("web.library.personalContext.writeFirst")
    : excess > 0
      ? t("web.library.personalContext.cutCharacters", { count: excess })
      : t("web.library.personalContext.save");
  const writable = access.kind === "write";
  const busy = Boolean(pending);
  const saving = pending === "save";

  function save() {
    if (!writable || pending) return;
    if (unavailable) {
      field.current?.focus();
      return;
    }
    const text = normalizeText(draft);
    const revision =
      attempted.current?.text === text
        ? attempted.current.revision
        : current.revision;
    attempted.current = { revision, text };
    void run(
      "save",
      async () => {
        const result = await source.save({
          revision,
          text,
        });
        if (result.ok || result.code !== "unavailable")
          attempted.current = undefined;
        return result;
      },
      ({ removed }) => {
        onDone(removed);
      },
    );
  }

  useEffect(() => {
    field.current?.focus();
  }, []);

  useEffect(() => {
    onDirtyChange(draft !== (start.text ?? ""));
  }, [draft, onDirtyChange, start.text]);

  function readLatestAgain() {
    readAgain();
    (latestHeading.current ?? heading.current)?.focus({ preventScroll: true });
  }

  return (
    <PanelStep
      title={t(
        start.text === null
          ? "web.library.personalContext.addTitle"
          : "web.library.personalContext.editTitle",
      )}
      titleHidden
      moved={false}
      headingRef={heading}
    >
      {changed && (
        <StepOutcome
          session={session}
          canRetry={writable}
          onRetry={writable ? save : undefined}
          onReadAgain={readLatestAgain}
        />
      )}
      {changed && (
        <div className={css.version}>
          <h3 ref={latestHeading} tabIndex={-1}>
            {t("web.library.personalContext.latestSavedText")}
          </h3>
          {current.text === null ? (
            <p className={css.empty}>
              {t("web.library.personalContext.empty")}
            </p>
          ) : (
            <PlainText>{current.text}</PlainText>
          )}
        </div>
      )}
      <Field invalid={Boolean(problem)}>
        <FieldLabel>
          {changed ? (
            t("web.library.personalContext.unsentEdits")
          ) : (
            <VisuallyHidden>
              {t("web.library.personalContext.title")}
            </VisuallyHidden>
          )}
        </FieldLabel>
        <Textarea
          ref={field}
          dir="auto"
          rows={10}
          maxRows={18}
          readOnly={saving}
          value={draft}
          onValueChange={setDraft}
        />
        <FieldDescription className={css.count}>
          {t("web.library.personalContext.characterCount", {
            count: format.number(count),
            limit: format.number(personalContextLimit),
          })}
        </FieldDescription>
        {problem && <FieldError match>{problem}</FieldError>}
      </Field>
      <SaveDisclosure agents={agents} newTab />
      {!writable && (
        <CapabilityLine cause="read-only">{access.reason}</CapabilityLine>
      )}
      {!changed && (
        <StepOutcome
          session={session}
          canRetry={writable}
          onRetry={writable ? save : undefined}
          onReadAgain={readLatestAgain}
        />
      )}
      <SidePanelActions
        other={
          <Button size="page-action" disabled={busy} onClick={onCancel}>
            {t("web.library.personalContext.cancel")}
          </Button>
        }
        main={
          <Button
            size="page-action"
            variant="primary"
            disabled={!writable || (busy && !saving)}
            focusableWhenDisabled={!writable}
            aria-disabled={(writable && unavailable) || undefined}
            data-disabled={!writable || unavailable || undefined}
            loading={saving}
            onClick={save}
          >
            {saveLabel}
          </Button>
        }
      />
    </PanelStep>
  );
}

type Step =
  | { kind: "read"; removed: readonly PersonalContextRemoval[] }
  | { kind: "edit"; start: PersonalContextDocument }
  | {
      kind: "share";
      start: PersonalContextDocument;
      draft?: Partial<Omit<PersonalContextShare, "revision">>;
    }
  | {
      kind: "preview";
      start: PersonalContextDocument;
      share: PersonalContextShare;
      preview: PersonalContextSharePreview;
    }
  | {
      kind: "sent";
      start: PersonalContextDocument;
      share: PersonalContextShare;
    };

/** One opening of the panel. All private text lives here, so unmounting it clears the text. */
export function PersonalContextPanel({
  source,
  access,
  myAgentsHref,
  now,
  lifecycle,
  returnFocus,
  onNavigate,
  onClose,
}: Omit<PersonalContextProps, "sessionKey"> & {
  myAgentsHref?: string;
  lifecycle: OverlayLifecycle;
  returnFocus: RefObject<HTMLElement | null>;
  onNavigate?: (href: string) => void;
  onClose: () => void;
}) {
  const t = useTranslations();
  const phone = useSidePanelPhone();
  const session = usePersonalContextSession(source);
  const {
    document,
    pending,
    outcome,
    run,
    readAgain,
    reload,
    clearOutcome,
    end,
  } = session;
  const [{ step, moves }, setView] = useState<{ step: Step; moves: number }>({
    step: { kind: "read", removed: [] },
    moves: 0,
  });
  const [deletion, setDeletion] = useState<{
    revision: string;
    effect: string;
  }>();
  const holdMove = useContext(HoldMove);
  const registerLeaveGuard = useContext(RegisterLeaveGuard);
  const [draftDirty, setDraftDirty] = useState(false);
  const [pendingLeave, setPendingLeave] = useState<
    { kind: "back" } | { kind: "navigate"; href: string; proceed: () => void }
  >();
  const skipUnloadRef = useRef(false);
  const leaveGuardReleaseRef = useRef<(() => void) | undefined>(undefined);
  const reportDirty = useCallback((dirty: boolean) => {
    setDraftDirty(dirty);
  }, []);
  const holdDraft =
    step.kind === "edit" || step.kind === "share" || step.kind === "preview";
  useEffect(() => (holdDraft ? holdMove() : undefined), [holdDraft, holdMove]);
  useEffect(() => {
    if (!draftDirty) return;
    skipUnloadRef.current = false;
    const ask = (event: BeforeUnloadEvent) => {
      if (skipUnloadRef.current) return;
      event.preventDefault();
    };
    window.addEventListener("beforeunload", ask);
    return () => {
      window.removeEventListener("beforeunload", ask);
    };
  }, [draftDirty]);
  useEffect(() => {
    if (!draftDirty) return;
    const release = registerLeaveGuard((href, proceed) => {
      setPendingLeave({ kind: "navigate", href, proceed });
      return true;
    });
    leaveGuardReleaseRef.current = release;
    return () => {
      release();
      if (leaveGuardReleaseRef.current === release) {
        leaveGuardReleaseRef.current = undefined;
      }
    };
  }, [draftDirty, registerLeaveGuard]);
  useBackStep(draftDirty && lifecycle.open, true, () => {
    setPendingLeave({ kind: "back" });
    return true;
  });
  const stepHeading = useRef<HTMLHeadingElement>(null);
  const deleteButton = useRef<HTMLButtonElement>(null);
  const menuTrigger = useRef<HTMLButtonElement>(null);
  const retryButton = useRef<HTMLButtonElement>(null);
  const confirming =
    (step.kind === "read" || step.kind === "sent") &&
    deletion?.revision === document?.revision
      ? deletion
      : undefined;
  const agents = { href: myAgentsHref, onNavigate };

  function go(next: Step) {
    if (next.kind === "read" || next.kind === "sent") setDraftDirty(false);
    setView((view) => ({ step: next, moves: view.moves + 1 }));
  }
  function showSaved(removed: readonly PersonalContextRemoval[] = []) {
    go({ kind: "read", removed });
  }
  function previewDeletion() {
    if (!document) return;
    const { revision } = document;
    void run(
      "preview-delete",
      () => source.previewDelete({ revision }),
      ({ effect }) => {
        setDeletion({ revision, effect });
      },
    );
  }

  const writes = access.kind === "write";
  const canClear = access.kind === "clear";
  const hasText = document?.text !== null && document?.text !== undefined;
  const hasProposal = Boolean(document?.proposal);
  const hasMenuDelete = hasText && (writes || canClear);
  const showMenu =
    step.kind === "read" &&
    !session.readFailure &&
    ((hasProposal && (writes || (canClear && hasText))) ||
      (!hasProposal && writes && hasText));
  const menu =
    showMenu && document ? (
      <Menu presentation={phone ? "sheet" : "popover"}>
        <MenuTrigger
          render={
            <IconButton
              ref={menuTrigger}
              icon={Ellipsis}
              size={phone ? "touch" : "md"}
              label={t("web.library.personalContext.moreActions")}
              disabled={
                Boolean(pending) &&
                !(hasMenuDelete && pending === "preview-delete")
              }
              loading={hasMenuDelete && pending === "preview-delete"}
            />
          }
        />
        <MenuContent align="end">
          {hasProposal && writes && (
            <MenuItem
              value="edit"
              disabled={Boolean(pending)}
              onSelect={() => {
                if (pending) return;
                clearOutcome();
                go({ kind: "edit", start: document });
              }}
            >
              {t(
                document.text === null
                  ? "web.library.personalContext.add"
                  : "web.library.personalContext.edit",
              )}
            </MenuItem>
          )}
          {hasProposal && writes && hasText && (
            <MenuItem
              value="share"
              disabled={Boolean(pending)}
              onSelect={() => {
                if (document.text === null || pending) return;
                clearOutcome();
                go({ kind: "share", start: document });
              }}
            >
              {t("web.library.personalContext.proposeToKnowledge")}
            </MenuItem>
          )}
          {hasMenuDelete && (
            <MenuItem
              value="delete"
              variant="danger"
              disabled={Boolean(pending)}
              onSelect={previewDeletion}
            >
              {t("web.library.personalContext.delete")}
            </MenuItem>
          )}
        </MenuContent>
      </Menu>
    ) : undefined;

  return (
    <SidePanel
      variant="record"
      className={css.panel}
      label={t("web.library.personalContext.title")}
      recordHeader={{
        title: t("web.library.personalContext.title"),
        actions: menu,
      }}
      closeLabel={t("web.library.personalContext.close")}
      open={lifecycle.open}
      onOpenChange={(open) => {
        if (!open) {
          void leaveBackStep();
          end();
          onClose();
        }
      }}
      onOpenChangeComplete={lifecycle.onOpenChangeComplete}
      returnFocus={returnFocus}
    >
      {step.kind === "read" ? (
        <ReadStep
          key={moves}
          session={session}
          access={access}
          agents={agents}
          removed={step.removed}
          moved={moves > 0}
          confirming={Boolean(confirming)}
          now={now}
          headingRef={stepHeading}
          deleteButtonRef={deleteButton}
          retryButtonRef={retryButton}
          onEdit={() => {
            if (!document || pending) return;
            clearOutcome();
            go({ kind: "edit", start: document });
          }}
          onShare={() => {
            if (!document || document.text === null || pending) return;
            clearOutcome();
            go({ kind: "share", start: document });
          }}
          onDelete={previewDeletion}
          onApprove={() => {
            if (!document?.proposal || pending) return;
            const { revision, proposal } = document;
            if (
              !isTextRead(
                personalProposalReadKey(revision, proposal.id, proposal.text),
              )
            )
              return;
            void run(
              "approve",
              () => source.approve({ revision, proposal: proposal.id }),
              () => {
                showSaved();
              },
            );
          }}
          onDecline={() => {
            if (!document?.proposal || pending) return;
            const { revision, proposal } = document;
            void run(
              "decline",
              () => source.decline({ revision, proposal: proposal.id }),
              () => {
                showSaved();
              },
            );
          }}
        />
      ) : step.kind === "edit" ? (
        <EditStep
          key={moves}
          session={session}
          source={source}
          access={access}
          start={step.start}
          agents={agents}
          onDirtyChange={reportDirty}
          onDone={showSaved}
          onCancel={() => {
            clearOutcome();
            showSaved();
          }}
        />
      ) : step.kind === "share" ? (
        <ShareStep
          key={moves}
          session={session}
          source={source}
          access={access}
          start={step.start}
          initial={step.draft}
          moved={moves > 0}
          onDirtyChange={reportDirty}
          onPreview={(preview, share, from) => {
            go({ kind: "preview", start: from, share, preview });
          }}
          onCancel={() => {
            clearOutcome();
            showSaved();
          }}
        />
      ) : step.kind === "preview" ? (
        <SharePreview
          key={moves}
          session={session}
          source={source}
          access={access}
          start={step.start}
          share={step.share}
          preview={step.preview}
          moved={moves > 0}
          onDirtyChange={reportDirty}
          onSent={(from) => {
            go({ kind: "sent", start: from, share: step.share });
          }}
          onCancel={() => {
            clearOutcome();
            go({
              kind: "share",
              start: document ?? step.start,
              draft:
                document && document.revision !== step.start.revision
                  ? { path: step.share.path, summary: step.share.summary }
                  : {
                      firstLine: step.share.firstLine,
                      lastLine: step.share.lastLine,
                      path: step.share.path,
                      summary: step.share.summary,
                    },
            });
          }}
          onReadAgain={() => {
            go({
              kind: "share",
              start: document ?? step.start,
              draft: { path: step.share.path, summary: step.share.summary },
            });
            readAgain();
          }}
          onReload={() => {
            setDeletion(undefined);
            reload();
            showSaved();
          }}
        />
      ) : (
        <SentStep
          key={moves}
          session={session}
          source={source}
          start={step.start}
          share={step.share}
          moved={moves > 0}
          confirming={Boolean(confirming)}
          agents={agents}
          headingRef={stepHeading}
          deleteButtonRef={deleteButton}
          onKeep={() => {
            clearOutcome();
            showSaved();
          }}
          onRemoved={showSaved}
          onDelete={previewDeletion}
        />
      )}
      <OverlayPresence selection={confirming}>
        {({ revision, effect }, presence) => (
          <ConfirmDialog
            {...presence}
            tone="danger"
            title={t("web.library.personalContext.deleteTitle")}
            description={effect}
            cancelLabel={t("web.library.personalContext.cancel")}
            confirmLabel={t("web.library.personalContext.delete")}
            dismissible={pending !== "delete"}
            confirmLoading={pending === "delete"}
            finalFocus={() =>
              deleteButton.current?.isConnected
                ? deleteButton.current
                : menuTrigger.current?.isConnected
                  ? menuTrigger.current
                  : retryButton.current?.isConnected
                    ? retryButton.current
                    : stepHeading.current
            }
            onOpenChange={(open, details) => {
              if (open) return;
              if (pending === "delete" || details.reason === "action")
                details.cancel();
              else {
                clearOutcome();
                setDeletion(undefined);
              }
            }}
            onConfirm={() => {
              void run(
                "delete",
                () => source.delete({ revision }),
                () => {
                  setDeletion(undefined);
                  showSaved();
                },
              );
            }}
          >
            {presence.open && (
              <OutcomeRefresh.Provider value={session.checkAgain}>
                <OutcomeLine outcome={outcome} onRetry={outcome?.retry} />
              </OutcomeRefresh.Provider>
            )}
          </ConfirmDialog>
        )}
      </OverlayPresence>
      {pendingLeave && (
        <ConfirmDialog
          open
          tone="danger"
          title={t("web.library.confirm.discardTitle")}
          description={t("web.library.confirm.discardDescription")}
          cancelLabel={t("web.library.personalContext.cancel")}
          confirmLabel={t("web.library.confirm.discardVerb")}
          onOpenChange={(open, details) => {
            if (!open) {
              if (details.reason !== "action") clearBackTarget();
              setPendingLeave(undefined);
            }
          }}
          onConfirm={() => {
            const leave = pendingLeave;
            setPendingLeave(undefined);
            leaveGuardReleaseRef.current?.();
            leaveGuardReleaseRef.current = undefined;
            skipUnloadRef.current = true;
            setDraftDirty(false);
            void leaveBackStep(leave.kind === "back").then((jumped) => {
              end();
              onClose();
              if (leave.kind === "navigate") leave.proceed();
              else if (!jumped) window.history.back();
            });
          }}
        />
      )}
    </SidePanel>
  );
}
