"use client";

import { useTranslations } from "#translator";
import { WaitingRequestBar, type RoadActor } from "@lorebay/ui/goal-live-road";
import { OutcomeLine } from "@lorebay/ui/outcome-line";
import { Notice } from "@lorebay/ui/notice";
import { useEffect, useState } from "react";
import type { GoalOutline, GoalReadCheck } from "../../api/goals";
import type { LiveViewChoice } from "../../api/view-choices";
import { useAppNavigate, useAppRefresh } from "../../shell/navigation";
import {
  GoalLiveView,
  type LiveViewAddress,
} from "../../views/spaces/outlines/goal-live-view/goal-live-view";
import { saveLiveViewChoiceAction } from "../actions/view-choice";
import type { GoalClientProps } from "./goal-client";
import { useGoalDecision } from "./goal-decision";
import { projectGoalLive } from "./goal-live-projection";
import { goalCanConfirm } from "./goal-projection";
import { usePhone } from "./use-phone";
import { useReadOnReturn } from "./use-read-on-return";

const zooms = ["overview", "chapters", "detail"] as const;
const noAction = () => {};

function atChapter(at: string | undefined, zoom: number): LiveViewAddress {
  return {
    zoom,
    chapterId: at,
    open: at ? { kind: "chapter", id: at } : undefined,
  };
}

function chapterAt({ open, zoom, chapterId }: LiveViewAddress) {
  if (open?.kind === "chapter") return open.id;
  return !open && zoom === 2 ? chapterId : undefined;
}

type Props = Omit<GoalClientProps, "goal" | "inboxNoticeHref"> & {
  outline: GoalOutline & { header: NonNullable<GoalOutline["header"]> };
  choice: LiveViewChoice;
  at?: string;
};

export function GoalLiveClient({ outline, choice, at, ...props }: Props) {
  const t = useTranslations();
  const phone = usePhone();
  const refresh = useAppRefresh();
  const navigate = useAppNavigate();
  const { goal, requests } = outline.header;
  const decision = useGoalDecision({ ...props, goal }, phone);
  const decisionStatus = decision.dialog ? undefined : decision.decisionStatus;
  const canConfirm =
    decision.canAct && decision.currentHasWait && goalCanConfirm(goal);
  const scene = projectGoalLive(
    t,
    outline,
    { ...props, ...props.scene },
    canConfirm,
  );
  const { pursuer, latest_update: update } = goal;
  const actors: Record<string, RoadActor> = {};
  function addActor(name: string, harness?: string, sponsor?: string) {
    const actor: RoadActor = { name, harness, tint: 1 };
    if (sponsor) actors[`${sponsor}'s ${name}`] = actor;
    actors[name] ??= actor;
    return actor;
  }
  const actor =
    pursuer &&
    addActor(pursuer.agent.name, pursuer.agent.vendor, pursuer.sponsor.name);
  if (update)
    addActor(update.agent.name, update.agent.vendor, update.sponsor.name);
  function addFinding({
    by,
    vendor,
    sponsor,
  }: GoalReadCheck["findings"][number]["source"]) {
    if (sponsor) addActor(by.name, vendor ?? undefined, sponsor.name);
  }
  function addAsker({ asker }: (typeof requests)[number]) {
    if (asker?.kind === "agent")
      addActor(asker.name, asker.vendor?.name, asker.sponsor.name);
  }
  for (const entry of outline.objects) {
    if (entry.kind === "finding") addFinding(entry.record.source);
    if (entry.kind === "outcome") addAsker(entry.record);
  }
  for (const { checks } of [goal, ...outline.chapters])
    for (const { findings } of checks)
      for (const { source } of findings) addFinding(source);
  for (const request of requests) addAsker(request);
  const [address, setAddress] = useState(() =>
    atChapter(at, at ? 2 : zooms.indexOf(choice.zoom)),
  );
  const [readAt, setReadAt] = useState(at);
  if (readAt !== at) {
    setReadAt(at);
    if (chapterAt(address) !== at) setAddress(atChapter(at, address.zoom));
  }
  useEffect(() => {
    function back() {
      const value = new URL(location.href).searchParams.get("at");
      setAddress((current) => atChapter(value ?? undefined, current.zoom));
    }
    window.addEventListener("popstate", back);
    return () => {
      window.removeEventListener("popstate", back);
    };
  }, []);
  useReadOnReturn(true, refresh);

  const needsHandoff = decision.claimedCount > 0 && !props.stepUpToken;
  return (
    <>
      <GoalLiveView
        {...props.scene}
        webBase={props.webBase}
        scene={scene}
        goalId={goal.id}
        goalKey={goal.key}
        actors={actors}
        phone={phone}
        initialMode="outline"
        shortcuts
        address={address}
        onAddressChange={(change) => {
          const next = change(address);
          const selected = chapterAt(next);
          const url = new URL(location.href);
          if (selected) url.searchParams.set("at", selected);
          else url.searchParams.delete("at");
          if (url.href !== location.href) history.pushState(null, "", url);
          setAddress(next);
          const zoom = zooms[next.zoom];
          if (zoom && next.zoom !== address.zoom) {
            void saveLiveViewChoiceAction({
              namespace: props.namespaceId,
              zoom,
            });
          }
        }}
        onNavigate={navigate}
        onCopyLink={noAction}
        canDecide={() => false}
        canStepUp={() => false}
        onStepUpDecision={noAction}
        onDecision={noAction}
        onUndo={noAction}
        canSuggest={false}
        canAssign={false}
        stopAuthority={
          decision.canWrite &&
          goal.pursuer &&
          goal.pursuer.sponsor.id === props.reader
            ? "direct"
            : undefined
        }
        onSuggest={noAction}
        onWithdrawSuggestion={noAction}
        confirmationBar={
          canConfirm
            ? (layout) => (
                <WaitingRequestBar
                  actor={actor ?? { name: "" }}
                  title={t("web.goalPages.waiting.isThisGoalAchieved")}
                  action={
                    needsHandoff
                      ? t("web.goalPages.waiting.notYet")
                      : t("web.goalPages.waiting.review")
                  }
                  phone={phone}
                  layout={layout}
                  position={1}
                  total={1}
                  disabled={decision.decisionLocked}
                  onPrevious={noAction}
                  onNext={noAction}
                  onOpen={() => {
                    if (needsHandoff) decision.openDialog({ kind: "not-yet" });
                    else void decision.openConfirm();
                  }}
                />
              )
            : undefined
        }
        spaceBanner={
          (decisionStatus || decision.notice) && (
            <>
              <OutcomeLine outcome={decisionStatus} />
              {decision.notice && (
                <Notice role="status">{decision.notice}</Notice>
              )}
            </>
          )
        }
      />
      {decision.decisionDialog}
    </>
  );
}
