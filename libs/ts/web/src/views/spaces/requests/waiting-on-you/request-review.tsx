"use client";

import { isTextRead, TextEnd } from "@lorebay/ui/read-first";
import { useRef, useState, type ReactNode } from "react";
import type { RouteNavigation } from "../../../../shell/route-navigation";
import {
  needsStepUp,
  type Decide,
  type Request,
  type Settled,
} from "../request";
import { knowledgeChangeReadKey, requestReadKey } from "../read-first-keys";
import { DecisionActions, DecisionEvidence } from "./decision-view";
import css from "./decision-view.module.css";
import { ChangeActions, KnowledgeReview } from "./knowledge-review";
import { SelectedReview } from "./review-evidence";

export type RequestReviewDecisions = {
  approve: (id: string) => (() => void) | undefined;
  decline: (id: string) => ((reason: string) => void) | undefined;
  approveRemaining?: () => void;
};

export type RequestReviewRegions = {
  title: string;
  evidence: ReactNode;
  actions: ReactNode;
  editing: boolean;
};

export interface RequestReviewProps {
  request: Request;
  phone: boolean;
  decide: (...details: Parameters<Decide>) => void;
  isDecisionAllowed: (verb: string) => boolean;
  navigation: RouteNavigation;
  decisions?: RequestReviewDecisions;
  settled?: Settled;
  /** The Cancel of the dialog that shows this review; the actions then end that dialog. */
  dialogCancel?: ReactNode;
  render: (regions: RequestReviewRegions) => ReactNode;
}

export function RequestReview({
  request,
  phone,
  decide,
  isDecisionAllowed,
  navigation,
  decisions,
  settled = {},
  dialogCancel,
  render,
}: RequestReviewProps) {
  const changes = request.changes;
  const readKey = requestReadKey(request);
  const changeKeys = changes
    ? Object.fromEntries(
        changes.map((change) => [
          change.id,
          knowledgeChangeReadKey(request.recordId ?? request.id, change),
        ]),
      )
    : undefined;
  const dialog = dialogCancel !== undefined;
  const [open, setOpen] = useState(changes?.[0]?.id ?? "");
  const [viewed, setViewed] = useState<readonly string[]>([]);
  const [declining, setDeclining] = useState("");
  const content = useRef<HTMLDivElement>(null);
  function focusChange() {
    const active = content.current?.querySelector<HTMLElement>(
      'button[aria-expanded="true"]',
    );
    active?.scrollIntoView({ block: "nearest" });
    active?.focus({ preventScroll: true });
  }
  function takeNext(id: string) {
    setOpen(id);
    requestAnimationFrame(focusChange);
  }
  const knowledgeBody = changes ? (
    <div ref={content} data-request-phone-pane={phone || undefined}>
      <KnowledgeReview
        changes={changes}
        entries={request.knowledgeEntries}
        targetTitle={request.target.title}
        asker={request.askerLabel ?? request.asker}
        phone={phone}
        openChange={open}
        setOpenChange={setOpen}
        viewed={viewed}
        view={(id) => {
          setViewed((current) =>
            current.includes(id) ? current : [...current, id],
          );
        }}
        settled={settled}
        textKeys={changeKeys}
        approve={decisions?.approve ?? (() => undefined)}
        decline={decisions?.decline ?? (() => undefined)}
        declining={declining}
        setDeclining={setDeclining}
        locked={!decisions || needsStepUp(request)}
      />
    </div>
  ) : null;
  if (!changes || needsStepUp(request) || request.review || request.reviewError)
    return (
      <DecisionActions
        request={request}
        textKey={readKey}
        phone={phone}
        stacked
        decide={decide}
        navigation={navigation}
        isDecisionAllowed={isDecisionAllowed}
        dialog={dialog}
        dialogShell={dialog}
        dialogCancel={dialogCancel}
        presentation={
          request.target.section === "knowledge" && request.kind === "Review"
            ? "proposal"
            : undefined
        }
      >
        {({ fields, actions }) =>
          render({
            title: request.question,
            editing: Boolean(fields),
            evidence: (
              <>
                {request.review || request.reviewError ? (
                  <SelectedReview
                    request={request}
                    navigation={navigation}
                    spaceName={
                      navigation.spaces?.find(
                        (item) => item.id === request.target.spaceId,
                      )?.name
                    }
                    phone={phone}
                    knowledge={!needsStepUp(request) ? decisions : undefined}
                    knowledgeSuspended={needsStepUp(request)}
                  />
                ) : (
                  (knowledgeBody ?? (
                    <DecisionEvidence
                      request={request}
                      navigation={navigation}
                    />
                  ))
                )}
                {fields}
                <TextEnd textKey={readKey} />
              </>
            ),
            actions: dialog ? (
              actions
            ) : (
              <div
                className={css.actionRegion}
                data-footer=""
                data-phone={phone || undefined}
              >
                {actions}
              </div>
            ),
          })
        }
      </DecisionActions>
    );
  return render({
    title: request.target.title,
    editing: Boolean(declining),
    evidence: knowledgeBody,
    actions: !declining && (
      <ChangeActions
        changes={changes}
        actionSize={phone ? "touch" : "lg"}
        viewed={viewed}
        settled={settled}
        textKeys={changeKeys}
        openKey={changeKeys?.[open]}
        nextChange={() => {
          const next =
            changes.find(
              ({ id }) => !settled[id] && !isTextRead(changeKeys?.[id]),
            ) ?? changes.find(({ id }) => !settled[id] && !viewed.includes(id));
          if (next) takeNext(next.id);
        }}
        onReviewReady={focusChange}
        approveRemaining={decisions?.approveRemaining}
        dialog={dialog}
        dialogShell={dialog}
        dialogCancel={dialogCancel}
      />
    ),
  });
}
