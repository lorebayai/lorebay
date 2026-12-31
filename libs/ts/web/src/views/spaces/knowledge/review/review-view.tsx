"use client";

import { useTranslations } from "#translator";
import { useFormats } from "@lorebay/ui/format";
import { isReleased } from "../../../../capabilities";
import { FrameWebBase } from "../../../../shell/app-frame";
import { PageListState } from "../../../../shell/state-view";
import { AddressStateView } from "../../../../shell/not-found/address-state-view";
import {
  allowedRouteHref,
  sceneScopeKey,
  viewStateKey,
  type SceneNavigation,
} from "../../../../shell/route-navigation";
import type { GoalDecisionResult } from "../../goals/confirm-achieved/confirm-achieved-view";
import { knowledgeAddress } from "../health/health-model";
import { Button } from "@lorebay/ui/button";
import { Icon } from "@lorebay/ui/icon";
import { IconButton } from "@lorebay/ui/icon-button";
import { observeBlockScrollEdges } from "@lorebay/ui/scroll-edges";
import { Agent, Face } from "@lorebay/ui/space-list";
import { Spine } from "@lorebay/ui/spine";
import { FrameOfflineNotice } from "../../../../shell/frame-offline-notice";
import {
  Menu,
  MenuContent,
  MenuRadioGroup,
  MenuRadioItem,
  MenuTrigger,
} from "@lorebay/ui/menu";
import { OutcomeLine } from "@lorebay/ui/outcome-line";
import {
  ArrowLeft,
  FilePlus2,
  FileText,
  SlidersHorizontal,
} from "lucide-react";
import {
  useContext,
  useLayoutEffect,
  useRef,
  useState,
  type KeyboardEvent,
  type ReactNode,
  type Ref,
} from "react";
import { AgeLine } from "@lorebay/ui/age-line";
import type { RecordComments } from "../../comments/comments-panel";
import { FocusedReview } from "./focused-review";
import type { TakeBackChange } from "./review-change-actions";
import {
  leftToDecide,
  proposalDecisions,
  proposalRevision,
  reviewChangeKey,
  type Decisions,
  type ReviewContext,
  type ReviewEntryIntent,
  type ReviewOpening,
  type ReviewProposal,
  type StartReviewNotMe,
} from "./review-model";
import { refusalText, thrownWrite } from "../../../../shell/action-result";
import css from "./review-view.module.css";

const groupIds = ["you", "also", "agents"] as const;

export interface ReviewViewProps extends SceneNavigation {
  proposals: readonly ReviewProposal[];
  decisions: Decisions;
  otherWaits: readonly number[];
  phone: boolean;
  byFolder?: boolean;
  onByFolderChange?: (byFolder: boolean) => void;
  initial?: string;
  opening: ReviewOpening;
  hiddenRules: number;
  context: (proposal: ReviewProposal) => ReviewContext;
  onEntry: (id: string, intent?: ReviewEntryIntent) => void;
  onBack: () => void;
  onSettle: (
    proposal: ReviewProposal,
    decisions: Decisions,
    subject: { namespace: string; spaceId: string; proposalId: string },
  ) => GoalDecisionResult | Promise<GoalDecisionResult>;
  onTakeBack?: TakeBackChange;
  onNotMe?: StartReviewNotMe;
  completedAction?: ReactNode;
  spaceBanner?: ReactNode;
  /** Rendered while `proposal` is the one on screen. */
  signal?: (proposal: ReviewProposal) => ReactNode;
  paneRef?: Ref<HTMLElement>;
  commentsFor?: (proposal: ReviewProposal) => RecordComments | undefined;
  editOnApprove?: boolean;
  approveAll?: boolean;
  writesClosed?: boolean;
}

export function ReviewView(props: ReviewViewProps) {
  const t = useTranslations();
  const frameBase = useContext(FrameWebBase);
  const claimed = useRef(new Set<string>());
  const [results, setResults] = useState<
    ReadonlyMap<string, NonNullable<GoalDecisionResult>>
  >(new Map());
  const capture = {
    results,
    submit(
      keys: readonly string[],
      target: string,
      send: () => GoalDecisionResult | Promise<GoalDecisionResult>,
    ) {
      if (!keys.length || keys.some((key) => claimed.current.has(key))) return;
      for (const key of keys) claimed.current.add(key);
      setResults((current) =>
        new Map(current).set(target, { kind: "pending" }),
      );
      async function run() {
        try {
          const answer = await send();
          if (!answer) return;
          if (answer.kind === "refused" || answer.kind === "unknown")
            for (const key of keys) claimed.current.delete(key);
          setResults((current) => new Map(current).set(target, answer));
        } catch (error) {
          const raw = thrownWrite(error);
          const answer =
            raw.kind === "refused"
              ? {
                  kind: "refused" as const,
                  message: refusalText(t, raw) ?? raw.message,
                }
              : "messageKey" in raw
                ? {
                    kind: "unknown" as const,
                    message: refusalText(t, raw) ?? raw.message,
                  }
                : raw;
          for (const key of keys) claimed.current.delete(key);
          setResults((current) => new Map(current).set(target, answer));
        }
      }
      void run();
    },
  };
  const scope = { ...props, webBase: props.webBase ?? frameBase };
  const baseHref = knowledgeAddress(scope);
  if (!baseHref)
    return (
      <AddressStateView
        state="unknown"
        phone={props.phone}
        onBack={props.onBack}
      />
    );
  return (
    <KnowledgeReview
      key={sceneScopeKey(scope)}
      {...scope}
      baseHref={baseHref}
      capture={capture}
    />
  );
}

function KnowledgeReview({
  namespace,
  spaceId,
  webBase,
  baseHref,
  navigation,
  capture,
  onByFolderChange,
  proposals,
  decisions,
  otherWaits,
  phone,
  byFolder,
  initial,
  opening,
  hiddenRules,
  context,
  onEntry,
  onBack,
  onSettle,
  onTakeBack,
  onNotMe,
  completedAction,
  spaceBanner,
  signal,
  paneRef,
  commentsFor,
  editOnApprove = true,
  approveAll = true,
  writesClosed = false,
}: ReviewViewProps & {
  webBase: string;
  baseHref: string;
  capture: {
    results: ReadonlyMap<string, NonNullable<GoalDecisionResult>>;
    submit: (
      keys: readonly string[],
      target: string,
      send: () => GoalDecisionResult | Promise<GoalDecisionResult>,
    ) => void;
  };
}) {
  const [localGrouping, setGrouping] = useState("batch");
  const grouping =
    byFolder === undefined ? localGrouping : byFolder ? "folder" : "batch";
  const canWrite = navigation.permissions?.has("write_content") === true;
  function settle(proposal: ReviewProposal, results: Decisions) {
    if (!canWrite) return;
    const changes = proposal.changes.filter((change) => !!results[change.id]);
    const keys = changes.map((change) =>
      viewStateKey(namespace, spaceId, reviewChangeKey(proposal.id, change)),
    );
    capture.submit(keys, viewStateKey(namespace, spaceId, proposal.id), () =>
      onSettle(proposal, results, {
        namespace,
        spaceId,
        proposalId: proposal.id,
      }),
    );
  }
  function reviewContext(proposal: ReviewProposal) {
    const supplied = context(proposal);
    return {
      ...supplied,
      baseHref,
      webBase,
      navigation,
      space: {
        ...supplied.space,
        href:
          allowedRouteHref(webBase, navigation, supplied.space.href, "space", {
            spaceId,
          }) ?? "",
      },
      entryHref: (id: string) =>
        allowedRouteHref(
          webBase,
          navigation,
          supplied.entryHref?.(id),
          "knowledge",
          { spaceId },
        ),
    };
  }
  function comments(proposal: ReviewProposal) {
    const record = isReleased("comments", navigation.released)
      ? commentsFor?.(proposal)
      : undefined;
    if (!record) return;
    return canWrite
      ? record
      : {
          ...record,
          onSend: undefined,
          onEdit: undefined,
          onDelete: undefined,
          onRemoveText: undefined,
        };
  }
  const [selected, setSelected] = useState<string | undefined | null>(initial);
  const [declineDraft, setDeclineDraft] = useState<{
    proposal: ReviewProposal;
    wasReadOnly: boolean;
  }>();
  if (writesClosed && declineDraft && !declineDraft.wasReadOnly)
    setDeclineDraft({ ...declineDraft, wasReadOnly: true });
  const [openingRevision] = useState(() => {
    const proposal = proposals.find(({ id }) => id === initial);
    return proposal && proposalRevision(proposal);
  });
  const [viewed, setViewed] = useState<Record<string, readonly string[]>>({});
  const page = useRef<HTMLElement>(null);
  const queueRef = useRef<HTMLDivElement>(null);
  const restoreRow = useRef<string>(undefined);
  const [focusPane, setFocusPane] = useState(false);
  const [refusal, setRefusal] = useState<GoalDecisionResult>();
  const pageHeading = useRef<HTMLHeadingElement>(null);
  useLayoutEffect(() => {
    if (queueRef.current) return observeBlockScrollEdges(queueRef.current);
  }, []);
  useLayoutEffect(() => {
    // The refresh after a refusal can remove the row, taking its button and dialog with it.
    if (refusal && document.activeElement === document.body)
      pageHeading.current?.focus();
  }, [refusal, proposals]);
  const t = useTranslations();
  const format = useFormats();
  const queue = proposals
    .map((proposal) => {
      const standing = proposalDecisions(proposal, decisions);
      const left = proposal.changes.filter(
        (change) =>
          (!change.stale ||
            (change.staleReason !== "removed" &&
              (proposal.mine || !change.noDeclineDecision))) &&
          !change.withdrawn &&
          !standing[change.id],
      );
      return { proposal, left, count: left.length };
    })
    .filter(
      ({ proposal, count }) =>
        count &&
        !proposal.erasure &&
        proposal.condition !== "decided" &&
        proposal.condition !== "viewer",
    );
  const active =
    selected !== undefined
      ? selected
      : !phone
        ? queue.find(({ proposal }) => proposal.group === "you")?.proposal.id
        : undefined;
  const liveProposal = proposals.find(({ id }) => id === active);
  const keptProposal =
    declineDraft?.wasReadOnly &&
    (selected === undefined || selected === declineDraft.proposal.id)
      ? declineDraft.proposal
      : undefined;
  const current = liveProposal ?? keptProposal;
  const paneReadOnly = writesClosed || !liveProposal;
  const outcome =
    current &&
    capture.results.get(viewStateKey(namespace, spaceId, current.id));
  const currentComments =
    current && !current.erasure ? comments(current) : undefined;
  const revision = current && proposalRevision(current);
  const waits = [
    ...otherWaits,
    ...queue.flatMap(({ proposal, left }) =>
      left.filter(({ stale }) => !stale).map(() => proposal.hours),
    ),
  ];
  const groupControl = queue.length > 1 && (
    <Menu presentation={phone ? "sheet" : "popover"}>
      <MenuTrigger
        render={
          <IconButton
            size="sm"
            icon={SlidersHorizontal}
            label={t("web.knowledgeReview.reviewView.display")}
          />
        }
      />
      <MenuContent>
        <MenuRadioGroup
          value={grouping}
          onValueChange={(value) => {
            if (value !== "batch" && value !== "folder") return;
            setGrouping(value);
            onByFolderChange?.(value === "folder");
          }}
        >
          <MenuRadioItem value="batch">
            {t("web.knowledgeReview.reviewView.byBatch")}
          </MenuRadioItem>
          <MenuRadioItem value="folder">
            {t("web.knowledgeReview.reviewView.byFolder")}
          </MenuRadioItem>
        </MenuRadioGroup>
      </MenuContent>
    </Menu>
  );
  const empty = !queue.length && !current;
  const hasWaiting = queue.some(({ proposal }) => proposal.group === "you");

  function rowButtons() {
    return Array.from(
      page.current?.querySelectorAll<HTMLButtonElement>(
        "button[data-queue-row]",
      ) ?? [],
    );
  }

  async function takeBack(proposal: ReviewProposal, changeId: string) {
    setRefusal(undefined);
    const outcome = await onTakeBack?.(proposal, changeId);
    if (outcome?.kind !== "refused") return outcome;
    setRefusal(outcome);
    return undefined;
  }

  function choose(id: string, keyboard: boolean) {
    if (id !== current?.id) setDeclineDraft(undefined);
    setRefusal(undefined);
    restoreRow.current = id;
    setFocusPane(keyboard);
    setSelected(id);
    if (keyboard && id === current?.id) {
      requestAnimationFrame(() =>
        page.current
          ?.querySelector<HTMLElement>("[data-review-heading]")
          ?.focus(),
      );
    }
  }

  function handleQueueKeys(event: KeyboardEvent<HTMLUListElement>) {
    const rows = rowButtons();
    const index = rows.findIndex((row) => row === event.target);
    if (index < 0) return;
    let next: HTMLButtonElement | undefined;
    switch (event.key) {
      case "ArrowDown":
        next = rows[index + 1];
        break;
      case "ArrowUp":
        next = rows[index - 1];
        break;
      case "Home":
        next = rows[0];
        break;
      case "End":
        next = rows.at(-1);
        break;
      case "ArrowRight": {
        const id = rows[index]?.dataset.queueRow;
        if (id) choose(id, true);
        break;
      }
      default:
        return;
    }
    event.preventDefault();
    next?.focus();
  }

  function backFromReview() {
    setDeclineDraft(undefined);
    setSelected(null);
    requestAnimationFrame(() => {
      const row = rowButtons().find(
        (item) => item.dataset.queueRow === (restoreRow.current ?? active),
      );
      (
        row ??
        rowButtons()[0] ??
        page.current?.querySelector<HTMLButtonElement>("button")
      )?.focus();
    });
  }

  const renderRows = (rows: typeof queue) => (
    <ul className={css.rows} onKeyDown={handleQueueKeys}>
      {rows.map(({ proposal, left }) => {
        const isNew =
          proposal.changes.length === 1 && proposal.changes[0]?.kind === "new";
        const label =
          proposal.changes.length === 1 && proposal.changes[0]?.kind === "rule"
            ? proposal.title
            : leftToDecide(t, proposal, left, format.number(1));
        const selectedRow = proposal.id === active;
        return (
          <li key={proposal.id}>
            <button
              type="button"
              data-queue-row={proposal.id}
              className={css.queueRow}
              data-selected={selectedRow || undefined}
              aria-current={selectedRow ? "true" : undefined}
              title={label}
              onClick={(event) => {
                choose(proposal.id, event.detail === 0);
              }}
            >
              <Icon
                icon={isNew ? FilePlus2 : FileText}
                size="sm"
                className={css.rowIcon}
              />
              <span className={css.rowTitle}>{label}</span>
              <span className={css.rowActor}>
                {proposal.person ? (
                  <Face name={proposal.person.name} />
                ) : (
                  <Agent
                    name={proposal.agent}
                    bareName={proposal.bareAgentName}
                    harness={proposal.harness}
                  />
                )}
              </span>
            </button>
          </li>
        );
      })}
    </ul>
  );
  return (
    <article
      ref={page}
      className={css.page}
      data-review-view=""
      data-empty={empty || undefined}
      data-page-column="library"
      data-phone={phone || undefined}
    >
      {phone && !empty && (
        <Button
          className={css.back}
          variant="ghost"
          size="touch"
          leadingIcon={ArrowLeft}
          onClick={onBack}
        >
          {t("web.knowledgeReview.reviewView.backToKnowledge")}
        </Button>
      )}
      {!empty && (
        <header className={css.title}>
          <h1 ref={pageHeading} tabIndex={-1}>
            {t("web.knowledgeReview.reviewView.title")}
          </h1>
          <AgeLine hours={waits} phone={phone} />
        </header>
      )}
      {spaceBanner}
      <FrameOfflineNotice />
      <OutcomeLine outcome={refusal ?? outcome} />
      {current && signal?.(current)}
      <div
        className={css.trail}
        data-single={!current || undefined}
        data-empty={empty || undefined}
        data-no-queue={(!queue.length && Boolean(current)) || undefined}
      >
        {!phone && !empty && (
          <Spine
            folder={{
              id: "root",
              name: t("web.knowledgeReview.reviewView.title"),
              hue: "rules",
            }}
            depth={0}
            onOpen={onBack}
          />
        )}
        {(empty || queue.length > 0) && (
          <div ref={queueRef} className={css.queue} data-column="">
            {empty && (
              <PageListState
                title={t("web.knowledgeReview.reviewView.emptyTitle")}
                line={t("web.knowledgeReview.reviewView.emptyLine")}
                action={{
                  label: t("web.knowledgeReview.reviewView.backToKnowledge"),
                  onClick: onBack,
                }}
              />
            )}
            {groupIds.map((groupId) => {
              const items = queue.filter(
                ({ proposal }) => proposal.group === groupId,
              );
              if (!items.length) return null;
              const folders = [
                ...new Set(items.map(({ proposal }) => proposal.folder)),
              ];
              return (
                <section className={css.group} key={groupId}>
                  <header className={css.groupHeader}>
                    <h2>
                      {t("web.knowledgeReview.reviewView.group", {
                        id: groupId,
                      })}
                    </h2>
                    {(groupId === "you" ||
                      (!hasWaiting && groupId === queue[0]?.proposal.group)) &&
                      groupControl}
                  </header>
                  {grouping === "folder"
                    ? folders.map((folder) => {
                        const rows = items.filter(
                          ({ proposal }) => proposal.folder === folder,
                        );
                        const first = rows[0];
                        if (!first) return null;
                        return (
                          <div key={folder}>
                            <h3>{context(first.proposal).folderName}</h3>
                            {renderRows(rows)}
                          </div>
                        );
                      })
                    : renderRows(items)}
                </section>
              );
            })}
            {!!otherWaits.length && (
              <p className={css.plainCount}>
                {t("web.knowledgeReview.reviewView.otherWaits", {
                  count: otherWaits.length,
                })}
              </p>
            )}
            {!!hiddenRules && (
              <p className={css.plainCount}>
                {t("web.knowledgeReview.reviewView.hiddenRules", {
                  count: hiddenRules,
                })}
              </p>
            )}
          </div>
        )}
        {current && revision && (
          <div className={css.pane} data-knowledge-pane="">
            <FocusedReview
              key={viewStateKey(current.id, Boolean(current.erasure))}
              proposal={
                (!canWrite || paneReadOnly) &&
                !current.erasure &&
                current.condition !== "decided"
                  ? { ...current, condition: "viewer" }
                  : current
              }
              writesClosed={paneReadOnly}
              onDeclineDraftChange={(written) => {
                setDeclineDraft((previous) => {
                  if (written)
                    return previous?.proposal.id === current.id
                      ? previous
                      : { proposal: current, wasReadOnly: paneReadOnly };
                  return previous?.proposal.id === current.id
                    ? undefined
                    : previous;
                });
              }}
              decisions={decisions}
              completedAction={completedAction}
              paneRef={paneRef}
              comments={currentComments}
              phone={phone}
              opening={{
                ...(revision === openingRevision ? opening : { viewed: [] }),
                viewed:
                  viewed[revision] ??
                  (revision === openingRevision ? opening.viewed : []),
              }}
              context={reviewContext(current)}
              onViewedChange={(ids) => {
                setViewed((previous) => ({ ...previous, [revision]: ids }));
              }}
              editOnApprove={editOnApprove}
              approveAll={approveAll}
              onEntry={onEntry}
              onBack={backFromReview}
              focusOnOpen={focusPane}
              onDecision={(id, decision) => {
                if (selected === undefined) setSelected(current.id);
                settle(current, { [id]: decision });
              }}
              onTakeBack={onTakeBack && takeBack}
              onNotMe={onNotMe}
              // The phone's pane covers the page's line.
              outcome={phone ? (refusal ?? outcome) : undefined}
              onApproveAll={(results) => {
                if (selected === undefined) setSelected(current.id);
                settle(current, results);
              }}
            />
          </div>
        )}
      </div>
    </article>
  );
}
