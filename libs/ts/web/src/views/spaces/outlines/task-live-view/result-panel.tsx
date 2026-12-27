"use client";

import { useTranslations } from "#translator";
import { useFormats } from "@lorebay/ui/format";
import { TextEnd } from "@lorebay/ui/read-first";
import { viewStateKey } from "../../../../shell/route-navigation";
import { Button } from "@lorebay/ui/button";
import { Pip, RecordList, RecordRow } from "@lorebay/ui/goal-live-road";
import { StatusLabel, type StatusLabelValue } from "@lorebay/ui/status-label";
import { useLayoutEffect, useRef, useState } from "react";
import { ResultVerdictActions } from "../../requests/waiting-on-you/result-verdict";
import { resultReadKey } from "../../requests/read-first-keys";
import { OutcomeLine } from "@lorebay/ui/outcome-line";
import { ResultReview } from "../../requests/waiting-on-you/review-evidence";
import { Pips } from "../../tasks/task-page/frame";
import type { TaskPanelContext } from "./panel-context";
import { FileRows } from "./files-panel";
import { evidenceFile, verdictPermissions } from "./model";
import { PanelFrame } from "./panel-frame";
import { PersonLine } from "../goal-live-view/request-panel";
import css from "./task-panel.module.css";
import type { DecisionReview } from "../../../../api/decision-review";
import {
  taskDeclineDetails,
  taskResultFor,
  type CheckState,
} from "../../tasks/task-page/model";

const verdictKeys = {
  accepted: "web.outlines.result.verdictAccepted",
  returned: "web.outlines.result.verdictReturned",
  declined: "web.outlines.result.verdictDeclined",
} as const;
type CoreVerifiedState = Extract<
  DecisionReview,
  { kind: "result" }
>["task"]["result"]["verified"][number]["state"];
const verifiedStates = {
  passed: "checked",
  checked: "checked",
  claimed: "claimed-pass",
  claimed_pass: "claimed-pass",
  failed: "failed",
  unchecked: "not-run",
  not_run: "not-run",
} as const satisfies Record<
  CheckState | CoreVerifiedState,
  Extract<StatusLabelValue, { object: "verified" }>["state"]
>;

function verifiedStamp(state: CheckState | CoreVerifiedState) {
  return <StatusLabel object="verified" state={verifiedStates[state]} />;
}

export function ResultPanel({ view }: { view: TaskPanelContext }) {
  const t = useTranslations();
  const format = useFormats();
  const { scene, address } = view;
  const receipt = useRef<HTMLDivElement>(null);
  const lastVerdict = useRef(scene.verdict);
  const version = scene.version;
  const kept = scene.notice?.kind === "kept-version";
  const {
    stale,
    accept: canAccept,
    change: canChange,
    return: canReturn,
    decline: canDecline,
  } = verdictPermissions(scene, address);
  const full = taskResultFor(view.result, view.spaceId, view.taskId, version);
  const files = scene.files.filter(({ group }) => group === "review");
  const hidden = new Set(
    full?.task.result.deliverables
      .filter(({ hidden }) => hidden.length)
      .map(({ id }) => id),
  ).size;
  const decisionKey = viewStateKey(scene.id, scene.review?.requestId, version);
  const editorKey = viewStateKey(decisionKey, canAccept, canReturn, canDecline);
  const [refusalKey, setRefusalKey] = useState<string>();
  const submitted = useRef<string>(undefined);
  useLayoutEffect(() => {
    if (lastVerdict.current === scene.verdict) return;
    lastVerdict.current = scene.verdict;
    if (scene.verdict) receipt.current?.focus({ preventScroll: true });
  }, [scene.verdict]);

  const readKey =
    version !== undefined
      ? resultReadKey(view.spaceId, scene.id, version)
      : undefined;
  const renderFrame = (actions: React.ReactNode, fields?: React.ReactNode) => (
    <PanelFrame
      view={view}
      title={scene.title}
      context={
        <PersonLine
          name={scene.agent}
          actor={view.actor(scene.agent, scene.harness)}
        >
          {(address.version ?? version) !== undefined && (
            <>
              {" "}
              ·{" "}
              {t("web.outlines.task.version", {
                version: format.number(address.version ?? version ?? 0),
              })}
            </>
          )}
        </PersonLine>
      }
      actions={actions}
    >
      {stale ? (
        <p role="status">
          {t("web.outlines.result.staleNotice", {
            current: version !== undefined ? format.number(version) : "",
            answered:
              address.version !== undefined
                ? format.number(address.version)
                : "",
          })}
        </p>
      ) : (
        <>
          {scene.verdict && (
            <div
              className={css.receipt}
              role="status"
              tabIndex={-1}
              ref={receipt}
            >
              <strong>
                {t("web.outlines.result.verdictHeading", {
                  verdict: t(verdictKeys[scene.verdict]),
                  version: version !== undefined ? format.number(version) : "",
                })}
              </strong>
              {scene.verdictBy && (
                <PersonLine
                  name={scene.verdictBy}
                  actor={view.actor(scene.verdictBy)}
                >
                  {scene.verdictWhen && (
                    <>
                      {" "}
                      ·{" "}
                      {t("web.outlines.result.verdictWhen", {
                        when: scene.verdictWhen,
                      })}
                    </>
                  )}
                </PersonLine>
              )}
              {scene.verdictReason && <p>{scene.verdictReason}</p>}
            </div>
          )}
          <OutcomeLine
            outcome={
              refusalKey === editorKey
                ? {
                    kind: "refused",
                    message: t("web.outlines.result.declineRefused"),
                  }
                : undefined
            }
          />
          {fields}
          {!fields && full && (
            <ResultReview
              review={full}
              phone={view.phone}
              navigation={view.navigation}
              spaceId={view.spaceId}
              textKey={readKey}
              renderCheckpoint={(id) =>
                scene.chapters.some((chapter) => chapter.id === id) ? (
                  <Button
                    variant="ghost"
                    size="sm"
                    onClick={() => {
                      view.openChapter(id);
                    }}
                  >
                    {t("web.outlines.result.openCheckpoint")}
                  </Button>
                ) : undefined
              }
            />
          )}
          {!fields && !full && scene.tested.length > 0 && (
            <p className={css.tested}>
              <strong>{t("web.outlines.result.tested")}</strong>{" "}
              <Pips items={scene.tested} />
            </p>
          )}
          {!fields && scene.review && !scene.verdict && (
            <p className={css.reviewQuote}>
              <q>{scene.review.question}</q>
            </p>
          )}
          {!fields && scene.review && <p>{scene.review.headline}</p>}
          {!fields && files.length > 0 && (
            <FileRows files={files} view={view} />
          )}
          {!fields && hidden > 0 && (
            <p>{t("web.outlines.result.hiddenText", { count: hidden })}</p>
          )}
          {!fields && !full && scene.tested.length > 0 && (
            <section
              className={css.group}
              aria-label={t("web.outlines.result.evidence")}
            >
              <h3>{t("web.outlines.result.evidence")}</h3>
              <RecordList>
                {scene.tested.map((item) => {
                  const decidingEvidence =
                    item.outcomeEvidence &&
                    (item.state !== "claimed" ||
                      Boolean(item.words) ||
                      item.outcomeEvidence !== item.evidence)
                      ? item.outcomeEvidence
                      : undefined;
                  const originalEvidence = item.evidenceTombstone
                    ? item.evidenceFileKey
                      ? `${item.evidenceFileKey} · ${item.evidenceTombstone}`
                      : item.evidenceTombstone
                    : item.evidence && item.evidence !== decidingEvidence
                      ? item.evidence
                      : undefined;
                  const labelOriginal = Boolean(
                    decidingEvidence ||
                    (item.words &&
                      item.state !== "claimed" &&
                      item.state !== "unchecked"),
                  );
                  const proof = decidingEvidence
                    ? view.files.get(decidingEvidence)
                    : evidenceFile(view.files, item, originalEvidence);
                  const record = view.latest.get(item.id)?.record;
                  return (
                    <RecordRow
                      key={item.id}
                      title={item.title}
                      mark={
                        <Pip
                          state={item.state === "claimed" ? "says" : item.state}
                          size={20}
                        />
                      }
                      line={
                        <span className={css.evidenceLine}>
                          <span dir="auto">
                            {verifiedStamp(item.state)}
                            {item.words && ` · ${item.words}`}
                          </span>
                          {item.who && (
                            <PersonLine
                              name={item.who}
                              actor={view.actor(item.who, item.harness)}
                            >
                              {item.when &&
                                item.whenKind !== "claimed_pass" &&
                                ` · ${item.when}`}
                            </PersonLine>
                          )}
                          {decidingEvidence && (
                            <span dir="auto">{decidingEvidence}</span>
                          )}
                          {originalEvidence && (
                            <span dir="auto">
                              {labelOriginal
                                ? `${t("web.outlines.record.originalEvidence")} · ${originalEvidence}`
                                : originalEvidence}
                            </span>
                          )}
                        </span>
                      }
                      onClick={
                        proof
                          ? () => {
                              view.open({
                                kind: "file",
                                id: proof.id,
                                version: proof.version,
                              });
                            }
                          : record
                            ? () => {
                                view.open({
                                  kind: "record",
                                  id: record.id,
                                  revision: record.revision,
                                });
                              }
                            : undefined
                      }
                    />
                  );
                })}
              </RecordList>
            </section>
          )}
          {!fields &&
            !scene.canReview &&
            !scene.verdict &&
            !kept &&
            scene.review?.authority && <p>{scene.review.authority}</p>}
          {!fields && canAccept && (
            <p>
              {t.rich("web.outlines.result.acceptCloses", {
                version: version !== undefined ? format.number(version) : "",
                agent: scene.agent,
                v: (chunks) => <bdi>{chunks}</bdi>,
              })}
            </p>
          )}
          {!fields && !full && readKey && <TextEnd textKey={readKey} />}
        </>
      )}
    </PanelFrame>
  );

  if (stale)
    return renderFrame(
      <Button
        size="page-action"
        density="compact"
        variant="primary"
        onClick={() => {
          view.onAddressChange({ ...address, version });
        }}
      >
        {t("web.outlines.result.reviewVersion", {
          version: version !== undefined ? format.number(version) : "",
        })}
      </Button>,
    );

  if (full && version && (canAccept || canChange))
    return (
      <ResultVerdictActions
        asker={scene.agent}
        textKey={readKey}
        phone={view.phone}
        stacked
        stickyFooter={view.phone}
        overlayReasons
        actionSize="page-action"
        actionDensity="compact"
        canAccept={canAccept}
        acceptLabel={t("web.outlines.result.acceptVersion", {
          version: format.number(version),
        })}
        canRequestChanges={canReturn}
        canDecline={canDecline}
        key={editorKey}
        editorKeys={{ changes: editorKey, decline: editorKey }}
        currentTaskKey={scene.key}
        onDecide={(verdict, reason, _pointer, details) => {
          if (
            submitted.current === decisionKey ||
            !(verdict === "accepted"
              ? canAccept
              : verdict === "changes"
                ? canReturn
                : canDecline)
          )
            return;
          const decline =
            verdict === "declined"
              ? taskDeclineDetails(details, scene.key, view.duplicateTaskKeys)
              : undefined;
          if (verdict === "declined" && !decline) {
            setRefusalKey(editorKey);
            return;
          }
          submitted.current = decisionKey;
          setRefusalKey(undefined);
          view.onVerdict(
            version,
            verdict === "changes" ? "returned" : verdict,
            verdict === "declined" ? undefined : reason,
            decline ?? details,
          );
        }}
      >
        {({ fields, actions }) => renderFrame(actions, fields)}
      </ResultVerdictActions>
    );

  return renderFrame(undefined);
}
