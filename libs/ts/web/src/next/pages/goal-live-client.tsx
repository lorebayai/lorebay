"use client";

import { useTranslations } from "#translator";
import { WaitingRequestBar } from "@lorebay/ui/goal-live-road";
import { Notice } from "@lorebay/ui/notice";
import { useEffect, useState } from "react";
import type { GoalOutline } from "../../api/goals";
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
  const { goal } = outline.header;
  const decision = useGoalDecision({ ...props, goal }, phone);
  const canConfirm =
    decision.canAct && decision.currentHasWait && goalCanConfirm(goal);
  const scene = projectGoalLive(
    t,
    outline,
    { ...props, ...props.scene },
    canConfirm,
  );
  const agent = goal.pursuer?.agent;
  const actor = agent ? { name: agent.name, harness: agent.vendor } : undefined;
  const [address, setAddress] = useState(() =>
    atChapter(at, at ? 2 : zooms.indexOf(choice.zoom)),
  );
  const [readAt, setReadAt] = useState(at);
  if (readAt !== at) {
    setReadAt(at);
    setAddress(atChapter(at, address.zoom));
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
        actors={actor ? { [actor.name]: actor } : {}}
        phone={phone}
        initialMode="outline"
        shortcuts
        address={address}
        onAddressChange={(change) => {
          const next = change(address);
          const selected =
            next.open?.kind === "chapter"
              ? next.open.id
              : next.open
                ? next.chapterId
                : undefined;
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
        onBack={() => {
          navigate(scene.goalHref);
        }}
        onNavigate={navigate}
        onRetry={refresh}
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
          decision.notice && <Notice role="status">{decision.notice}</Notice>
        }
      />
      {decision.decisionDialog}
    </>
  );
}
