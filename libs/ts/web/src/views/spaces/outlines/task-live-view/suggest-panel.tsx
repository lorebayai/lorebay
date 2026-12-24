"use client";

import { Button } from "@lorebay/ui/button";
import { Textarea } from "@lorebay/ui/textarea";
import { useId, useState } from "react";
import { isReleased } from "../../../../capabilities";
import { suggestionWithdrawal, type TaskLiveRecord } from "./model";
import { recordAddress, type TaskPanelContext } from "./panel-context";
import { PanelFrame } from "./panel-frame";
import { PersonLine } from "../goal-live-view/request-panel";
import css from "./task-panel.module.css";

export function SuggestPanel({
  view,
  anchor,
}: {
  view: TaskPanelContext;
  anchor: TaskLiveRecord;
}) {
  const { scene, suggestion } = view;
  const [draft, setDraft] = useState("");
  const form = useId();
  const error = useId();
  const latest = view.latest.get(anchor.id)?.record;
  const receipt =
    suggestion?.anchor.id === anchor.id &&
    suggestion.anchor.revision === anchor.revision
      ? suggestion
      : undefined;
  const stale =
    receipt?.status === "Outdated" ||
    Boolean(latest && latest.revision > anchor.revision);
  const canSend = scene.canSuggest && !scene.terminal && !stale;
  const withdrawal = receipt && suggestionWithdrawal(receipt, view.readerId);
  const canWithdraw =
    !stale &&
    isReleased("suggestions", view.navigation.released) &&
    !view.availability &&
    !scene.notice &&
    view.navigation.permissions?.has("write_content") &&
    (view.address.version === undefined ||
      view.address.version === scene.version);
  const text = draft.trim();
  const tooLong = Array.from(text).length > 2000;
  const actions = receipt ? (
    canWithdraw && withdrawal ? (
      <Button
        size="page-action"
        density="compact"
        onClick={() => {
          view.onWithdraw(withdrawal);
          view.close();
        }}
      >
        Withdraw
      </Button>
    ) : undefined
  ) : canSend ? (
    <>
      <Button
        form={form}
        type="submit"
        size="page-action"
        density="compact"
        variant="primary"
        disabled={!text || tooLong}
      >
        Send
      </Button>
      <p className={css.muted}>Reaches {scene.agent} at its next call.</p>
    </>
  ) : undefined;
  return (
    <PanelFrame
      view={view}
      title={receipt ? "Suggestion" : `Suggest to ${scene.agent}`}
      context={
        <span className={css.suggestionPerson}>
          <PersonLine
            name={scene.agent}
            actor={view.actor(scene.agent, scene.harness)}
          />
        </span>
      }
      actions={actions}
    >
      <div className={css.suggestReceipt}>
        <strong>{anchor.title}</strong>
        <span>
          {anchor.id} · Revision&nbsp;{anchor.revision}
        </span>
      </div>
      {receipt ? (
        <div className={css.suggestReceipt} role="status">
          <span className={css.suggestionPerson}>
            <PersonLine
              name={receipt.author.name}
              actor={view.actor(receipt.author.name)}
            />
          </span>
          <p>
            <q>{receipt.text}</q>
          </p>
          {stale && <strong>Outdated · the anchor has changed</strong>}
          <ol className={css.receiptSteps} aria-label="Suggestion receipts">
            {receipt.receipts.map(({ stage, when, changed }) => {
              const record =
                changed &&
                view.records.get(recordAddress(changed.id, changed.revision))
                  ?.record;
              return (
                <li key={stage}>
                  <span>
                    <strong>
                      {stage === "Declined" ? "Not taken up" : stage}
                    </strong>{" "}
                    · {when}
                  </span>
                  {record && (
                    <Button
                      variant="ghost"
                      size="page-action"
                      density="compact"
                      onClick={() => {
                        view.open({
                          kind: "record",
                          id: record.id,
                          revision: record.revision,
                        });
                      }}
                    >
                      {record.title}
                    </Button>
                  )}
                  {stage === "Declined" && receipt.note && (
                    <PersonLine
                      name={scene.agent}
                      actor={view.actor(scene.agent, scene.harness)}
                    >
                      {" "}
                      <q>{receipt.note}</q>
                    </PersonLine>
                  )}
                </li>
              );
            })}
          </ol>
        </div>
      ) : canSend ? (
        <form
          className={css.editor}
          id={form}
          onSubmit={(event) => {
            event.preventDefault();
            if (!text || tooLong) return;
            view.onSuggest(anchor.id, anchor.revision, text);
            setDraft("");
          }}
        >
          <label>
            Your suggestion
            <Textarea
              rows={4}
              required
              value={draft}
              aria-invalid={tooLong || undefined}
              aria-describedby={tooLong ? error : undefined}
              onChange={(event) => {
                setDraft(event.target.value);
              }}
            />
          </label>
          {tooLong && (
            <p id={error} role="status">
              Suggestions hold up to 2,000 characters. Put longer text in a
              Knowledge entry and link it.
            </p>
          )}
        </form>
      ) : stale ? (
        <p>This record has changed.</p>
      ) : null}
      {stale && latest && latest.revision > anchor.revision && (
        <Button
          size="page-action"
          density="compact"
          onClick={() => {
            view.open({
              kind: "record",
              id: latest.id,
              revision: latest.revision,
            });
          }}
        >
          View revision {latest.revision}
        </Button>
      )}
    </PanelFrame>
  );
}
