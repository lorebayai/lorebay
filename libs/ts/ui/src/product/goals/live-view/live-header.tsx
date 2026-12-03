"use client";

import { Button } from "../../../primitives/button";
import { Icon } from "../../../icon";
import { IconButton } from "../../../primitives/icon-button";
import { Link } from "../../../primitives/link";
import { PhoneSheetAction } from "../../../patterns/phone-sheet";
import {
  Menu,
  MenuContent,
  MenuItem,
  MenuTrigger,
} from "../../../primitives/menu";
import { Notice } from "../../../primitives/notice";
import {
  SegmentedControl,
  SegmentedControlItem,
} from "../../../primitives/segmented-control";
import {
  ChevronDown,
  ChevronRight,
  CircleAlert,
  Ellipsis,
  Flag,
  Check,
  Circle,
  Clock,
  Copy,
  Maximize,
  type LucideIcon,
} from "lucide-react";
import { PinMoreSheet, type RecordPinControls } from "../../shared/pin-button";
import {
  CanvasActorTile,
  RecordHarness,
  RecordMark,
  type RoadActor,
} from "./record-mark";
import { useState, type ReactNode } from "react";
import { count } from "./records";
import type { PlanRevision } from "./records";
import local from "./live-header.module.css";
export interface LiveHeaderRecord {
  goal: string;
  goalHref: string;
  liveHref: string;
  canonicalHref?: string;
  status: string;
  why: string;
  tone: "off" | "ok" | "done" | "new";
  endState?: "achieved" | "dropped";
  ended?: string;
  pursuit?: "unassigned" | "paused" | "released";
  pursuitPrompt?: object;
  reopened?: object;
  agent: string;
  sponsor: string;
  reader: string;
  owner?: string;
  since: string;
  readerPresence?: string;
  round?: { number: number; cap?: number; age: string; nextUpdate: string };
  plan?: PlanRevision;
  asks: readonly unknown[];
  otherAsks?: readonly unknown[];
  availability?: string;
  availabilityAction?: { label: string; href: string };
  surface?: string;
}

export type StandingRhythm = {
  held: number;
  periods: number;
  exceptions: readonly {
    period: string;
    state: "failed" | "update-missing";
    detail?: string;
  }[];
  pace: string;
};

export interface LiveHeaderProps {
  scene: LiveHeaderRecord;
  standingRhythm?: StandingRhythm;
  actorByName: (name: string) => RoadActor;
  phone: boolean;
  pin?: RecordPinControls;
  enlargedText?: boolean;
  outlined: boolean;
  setOutlined: (outline: boolean) => void;
  paused: boolean;
  setPaused: (paused: boolean) => void;
  loading?: boolean;
  onHistory: () => void;
  onStop: () => void;
  onPlan: () => void;
  onCopyLink: (href: string) => void;
  notice?: ReactNode;
}

export function LiveHeader(props: LiveHeaderProps | TaskLiveHeaderProps) {
  return "task" in props ? (
    <TaskHeading {...props} />
  ) : (
    <GoalHeading {...props} />
  );
}

function LiveHeaderFrame({
  phone,
  enlargedText,
  task,
  outlined,
  title,
  tools,
  children,
}: {
  phone: boolean;
  enlargedText?: boolean;
  task?: boolean;
  outlined?: boolean;
  title: string;
  tools: ReactNode;
  children: ReactNode;
}) {
  return (
    <header
      className={local.header}
      data-large-text={enlargedText || undefined}
      data-task-header={task ? "" : undefined}
      data-phone={phone || undefined}
      data-outlined={outlined || undefined}
    >
      <div className={local.titleRow}>
        <h1 tabIndex={task ? -1 : undefined}>{title}</h1>
        {tools}
      </div>
      {children}
    </header>
  );
}

function LiveHeaderTools({
  menuLabel,
  phone,
  pin,
  showSwitch,
  outlined,
  setOutlined,
  liveHref,
  paused,
  setPaused,
  onHistory,
  onCopyLink,
  extraAction,
}: {
  menuLabel: string;
  phone: boolean;
  pin?: RecordPinControls;
  showSwitch: boolean;
  outlined: boolean;
  setOutlined: (outline: boolean) => void;
  liveHref: string;
  paused: boolean;
  setPaused?: (paused: boolean) => void;
  onHistory: () => void;
  onCopyLink: (href: string) => void;
  extraAction?: { label: string; run: () => void; icon?: LucideIcon };
}) {
  const pinMore = phone ? pin?.more : undefined;
  const trigger = (
    <IconButton size="page-action" icon={Ellipsis} label={menuLabel} />
  );
  const copyLink = () => {
    onCopyLink(liveHref);
  };
  const togglePaused =
    setPaused &&
    (() => {
      setPaused(!paused);
    });
  const pauseLabel = paused ? "Resume live view" : "Pause live view";
  return (
    <div className={local.viewTools}>
      {showSwitch && (
        <SegmentedControl
          size="page-action"
          aria-label="Show as"
          value={outlined ? "outline" : "canvas"}
          onValueChange={(value) => {
            if (value === "canvas" || value === "outline")
              setOutlined(value === "outline");
          }}
        >
          <SegmentedControlItem value="canvas">Canvas</SegmentedControlItem>
          <SegmentedControlItem value="outline">Outline</SegmentedControlItem>
        </SegmentedControl>
      )}
      {pin?.header && <div className={local.pinControls}>{pin.header}</div>}
      {pinMore ? (
        <PinMoreSheet
          {...pinMore}
          trigger={trigger}
          actions={
            <>
              <PhoneSheetAction icon={Copy} onClick={copyLink}>
                Copy link
              </PhoneSheetAction>
              <PhoneSheetAction onClick={onHistory}>History</PhoneSheetAction>
              {togglePaused && (
                <PhoneSheetAction onClick={togglePaused}>
                  {pauseLabel}
                </PhoneSheetAction>
              )}
              {extraAction && (
                <PhoneSheetAction
                  icon={extraAction.icon}
                  onClick={extraAction.run}
                >
                  {extraAction.label}
                </PhoneSheetAction>
              )}
            </>
          }
        />
      ) : (
        <Menu>
          <MenuTrigger render={trigger} />
          <MenuContent align="end">
            <MenuItem onClick={onHistory}>History</MenuItem>
            <MenuItem onClick={copyLink}>Copy link</MenuItem>
            {togglePaused && (
              <MenuItem onClick={togglePaused}>{pauseLabel}</MenuItem>
            )}
            {extraAction && (
              <MenuItem onClick={extraAction.run}>
                {extraAction.icon && <Icon icon={extraAction.icon} />}{" "}
                {extraAction.label}
              </MenuItem>
            )}
          </MenuContent>
        </Menu>
      )}
    </div>
  );
}

function GoalHeading({
  scene,
  standingRhythm,
  actorByName,
  phone,
  pin,
  enlargedText,
  outlined,
  setOutlined,
  paused,
  setPaused,
  loading,
  onHistory,
  onStop,
  onPlan,
  onCopyLink,
  notice,
}: LiveHeaderProps) {
  const [pursuitOpen, setPursuitOpen] = useState(false);
  const handoff = scene.pursuit === "unassigned" && !!scene.pursuitPrompt;
  const showControls = !loading && !handoff;
  const dropped = scene.endState === "dropped";
  return (
    <LiveHeaderFrame
      phone={phone}
      enlargedText={enlargedText}
      title={scene.goal}
      tools={
        (showControls || scene.reopened) && (
          <LiveHeaderTools
            menuLabel="More for this live view"
            phone={phone}
            pin={showControls && scene.liveHref ? pin : undefined}
            showSwitch={showControls && !phone}
            outlined={outlined}
            setOutlined={setOutlined}
            liveHref={scene.liveHref}
            paused={paused}
            setPaused={scene.ended ? undefined : setPaused}
            onHistory={onHistory}
            onCopyLink={onCopyLink}
            extraAction={
              !scene.ended && scene.pursuit !== "unassigned"
                ? { label: `How to stop ${scene.agent}`, run: onStop }
                : undefined
            }
          />
        )
      }
    >
      {!loading && (
        <div className={local.byline}>
          <Link
            href={scene.canonicalHref ?? scene.goalHref}
            className={local.status}
            data-live-goal-status=""
            data-tone={scene.tone}
            data-dropped={(dropped && phone) || undefined}
          >
            <Icon icon={scene.tone === "off" ? CircleAlert : Flag} />
            <strong>{scene.status}</strong>
            <span className={local.statusReason}>{scene.why}</span>
            <Icon icon={ChevronRight} />
          </Link>
          <div className={local.quickControls}>
            <details
              className={local.pursuit}
              onToggle={(event) => {
                setPursuitOpen(event.currentTarget.open);
              }}
            >
              <summary>
                Pursuit and plan <Icon icon={ChevronDown} />
              </summary>
              {pursuitOpen && (
                <div className={local.pursuitBody}>
                  {scene.pursuit === "unassigned" ? (
                    <p>No agent pursues this goal yet.</p>
                  ) : (
                    <>
                      <p>
                        <CanvasActorTile
                          actor={actorByName(scene.agent)}
                          size={24}
                        />{" "}
                        <span>
                          <strong>{scene.agent}</strong>{" "}
                          <RecordHarness actor={actorByName(scene.agent)} /> has
                          pursued this goal since {scene.since}
                        </span>
                      </p>
                      <p>
                        <RecordMark actor={actorByName(scene.sponsor)} />{" "}
                        <span>
                          {scene.sponsor}{" "}
                          <RecordHarness actor={actorByName(scene.sponsor)} />{" "}
                          sponsors {scene.agent}
                        </span>
                      </p>
                    </>
                  )}
                  <p>
                    <RecordMark
                      actor={actorByName(scene.owner ?? scene.reader)}
                    />{" "}
                    <span>
                      Owned by {scene.owner ?? scene.reader}{" "}
                      <RecordHarness
                        actor={actorByName(scene.owner ?? scene.reader)}
                      />{" "}
                      {scene.readerPresence && "· " + scene.readerPresence}
                    </span>
                  </p>
                  {scene.round && (
                    <p>
                      Round {scene.round.number}
                      {scene.round.cap &&
                        " of " +
                          String(scene.round.cap) +
                          " (" +
                          scene.agent +
                          "’s cap)"}{" "}
                      · {scene.round.age} · Update due {scene.round.nextUpdate}
                    </p>
                  )}
                  {scene.plan && (
                    <div className={local.planSummary}>
                      <p>
                        <Link
                          variant={"ink"}
                          render={<button type="button" />}
                          className={local.planLink}
                          onClick={() => {
                            onPlan();
                          }}
                        >
                          Plan rev {scene.plan.number} · {scene.plan.done} of{" "}
                          {scene.plan.total} items done ·{" "}
                          {scene.plan.discovered} discovered
                          {scene.plan.discoveredSince &&
                            ` since rev ${String(scene.plan.discoveredSince)}`}
                        </Link>
                      </p>
                      <div
                        className={local.planProgress}
                        role="img"
                        aria-label={
                          String(scene.plan.done) +
                          " of " +
                          String(scene.plan.total) +
                          " items done"
                        }
                      >
                        <span
                          style={{
                            inlineSize:
                              String(
                                (scene.plan.done /
                                  Math.max(1, scene.plan.total)) *
                                  100,
                              ) + "%",
                          }}
                        />
                      </div>
                      {scene.plan.progress && (
                        <p>
                          {scene.plan.progress.underWay} under way ·{" "}
                          {scene.plan.progress.planned} planned
                          {scene.plan.progress.failed > 0 &&
                            ` · ${String(scene.plan.progress.failed)} failed`}
                          {scene.plan.progress.canceled > 0 &&
                            ` · ${String(scene.plan.progress.canceled)} canceled`}
                        </p>
                      )}
                      {scene.plan.liveExceptions
                        ?.slice(0, 4)
                        .map((exception) => (
                          <p key={exception}>{exception}</p>
                        ))}
                      {scene.asks.length > 0 && (
                        <p>
                          Waiting on you · {count(scene.asks.length, "request")}
                        </p>
                      )}
                      {scene.otherAsks?.length ? (
                        <p>
                          {count(scene.otherAsks.length, "request")} waiting on
                          someone else
                        </p>
                      ) : null}
                    </div>
                  )}
                </div>
              )}
            </details>
            {phone && showControls && (
              <Button
                variant="secondary"
                size="page-action"
                onClick={() => {
                  setOutlined(!outlined);
                }}
              >
                {outlined ? "Canvas" : "Outline"}
              </Button>
            )}
          </div>
        </div>
      )}
      {!loading &&
        (notice || (
          <LiveViewNotice
            scene={scene}
            phone={phone}
            paused={paused}
            resume={() => {
              setPaused(false);
            }}
            history={onHistory}
          />
        ))}
      {!loading && standingRhythm && (
        <p className={local.rhythm}>
          <strong>Rhythm</strong>{" "}
          {[
            `held ${String(standingRhythm.held)} of ${count(standingRhythm.periods, "period")}`,
            ...standingRhythm.exceptions.map(
              ({ period, state, detail }) =>
                `${period} ${state === "failed" ? "failed" : "update missing"}${detail ? `, ${detail}` : ""}`,
            ),
            standingRhythm.pace,
          ].join(" · ")}
        </p>
      )}
    </LiveHeaderFrame>
  );
}

export interface TaskLiveHeaderProps {
  task: {
    title: string;
    status: string;
    elapsed: string;
    attempt: number;
    terminal?: "done" | "failed" | "canceled";
    detail: ReactNode;
    presence?: readonly RoadActor[];
    liveHref: string;
  };
  phone: boolean;
  pin?: RecordPinControls;
  loading?: boolean;
  outlined: boolean;
  setOutlined: (outline: boolean) => void;
  paused: boolean;
  setPaused?: (paused: boolean) => void;
  onHistory: () => void;
  onCopyLink: (href: string) => void;
  onFullScreen?: () => void;
  notice?: ReactNode;
  summary?: ReactNode;
}

function TaskHeading({
  task,
  phone,
  pin,
  loading,
  outlined,
  setOutlined,
  paused,
  setPaused,
  onHistory,
  onCopyLink,
  onFullScreen,
  notice,
  summary,
}: TaskLiveHeaderProps) {
  return (
    <LiveHeaderFrame
      phone={phone}
      task
      outlined={outlined}
      title={task.title}
      tools={
        !loading && (
          <LiveHeaderTools
            menuLabel="Live view options"
            phone={phone}
            pin={task.liveHref ? pin : undefined}
            showSwitch={!phone}
            outlined={outlined}
            setOutlined={setOutlined}
            liveHref={task.liveHref}
            paused={paused}
            setPaused={setPaused}
            onHistory={onHistory}
            onCopyLink={onCopyLink}
            extraAction={
              onFullScreen && !phone
                ? { label: "Full screen", run: onFullScreen, icon: Maximize }
                : undefined
            }
          />
        )
      }
    >
      {!loading && (
        <div className={local.byline}>
          <p className={local.taskStatus}>
            <Icon
              icon={
                task.terminal === "done"
                  ? Check
                  : task.terminal
                    ? CircleAlert
                    : task.status === "Working"
                      ? Circle
                      : Clock
              }
            />
            <strong>{task.status}</strong>
            <span>{task.elapsed}</span>
            {task.attempt >= 2 && <span>Attempt {task.attempt}</span>}
          </p>
          <details className={local.pursuit}>
            <summary>
              Task details <Icon icon={ChevronDown} />
            </summary>
            <div className={local.pursuitBody}>{task.detail}</div>
          </details>
          {!phone && Boolean(task.presence?.length) && (
            <div
              className={local.taskPresence}
              role="group"
              aria-label="People looking"
            >
              {task.presence?.map((actor) => (
                <span
                  key={actor.name}
                  role="img"
                  title={actor.name}
                  aria-label={actor.name}
                >
                  <RecordMark actor={actor} size="xs" />
                </span>
              ))}
            </div>
          )}
        </div>
      )}
      {summary}
      {notice}
    </LiveHeaderFrame>
  );
}

function LiveViewNotice({
  scene,
  phone,
  paused,
  resume,
  history,
}: {
  scene: LiveHeaderRecord;
  phone: boolean;
  paused: boolean;
  resume: () => void;
  history: () => void;
}) {
  const words = paused ? "Live view paused" : scene.availability;
  if (!words) return null;

  const destination = paused ? undefined : scene.availabilityAction;
  const historyAvailable =
    scene.surface === "archived" || scene.surface === "removed";
  const action = paused
    ? { label: "Resume live view", run: resume }
    : historyAvailable
      ? { label: "View history", run: history }
      : undefined;
  return (
    <div
      className={local.noticeLine}
      data-live-notice=""
      data-phone={phone || undefined}
    >
      <Notice role="status">{words}</Notice>
      {action &&
        (phone ? (
          <Link
            className={local.noticeAction}
            variant="inline"
            render={<button type="button" />}
            onClick={action.run}
          >
            <span className={local.noticeActionLabel}>{action.label}</span>
          </Link>
        ) : (
          <Button variant="ghost" size="page-action" onClick={action.run}>
            {action.label}
          </Button>
        ))}
      {destination && (
        <Link className={local.noticeLink} href={destination.href}>
          {destination.label}
        </Link>
      )}
    </div>
  );
}
