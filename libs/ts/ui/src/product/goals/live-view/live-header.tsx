"use client";

import { useTranslations } from "#translator";
import { SegmentedControlIndicator as UiSegmentedControlIndicator } from "@ui-sdk/react/segmented-control";
import { Button } from "../../../primitives/button";
import { Icon } from "../../../icon";
import { IconButton } from "../../../primitives/icon-button";
import { Link } from "../../../primitives/link";
import { CapabilityLine } from "../../../patterns/capability-line";
import {
  PhoneSheet,
  PhoneSheetAction,
  PhoneSheetContent,
  PhoneSheetTrigger,
} from "../../../patterns/phone-sheet";
import {
  Menu,
  MenuContent,
  MenuItem,
  MenuTrigger,
} from "../../../primitives/menu";
import { Notice } from "../../../primitives/notice";
import {
  Popover,
  PopoverContent,
  PopoverTrigger,
} from "../../../primitives/popover";
import {
  SegmentedControl,
  SegmentedControlItem,
} from "../../../primitives/segmented-control";
import { prefersReducedMotion } from "../../../primitives/sheet-motion/use-sheet-motion";
import { cx } from "../../../styles/cx";
import {
  ArrowLeft,
  ChevronDown,
  ChevronLeft,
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
import {
  PinIconButton,
  PinMoreSheet,
  type RecordPinControls,
} from "../../shared/pin-button";
import {
  CanvasActorTile,
  RecordHarness,
  RecordMark,
  type RoadActor,
} from "./record-mark";
import {
  useEffect,
  useRef,
  useState,
  type ComponentProps,
  type ReactNode,
} from "react";
import type { PlanRevision } from "./records";
import local from "./live-header.module.css";
import {
  AvatarStack,
  type AvatarStackPerson,
} from "../../../primitives/avatar";
interface LiveHeaderRecord {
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

export interface LiveOutlineHeader {
  backHref?: string;
  backLabel?: string;
  onBack?: () => void;
  byline?: { actor: RoadActor; text: ReactNode };
  alert?: string;
  extraMenu?: ReactNode;
  extraSheet?: ReactNode;
  onOpenCanvas?: () => void;
  mapLabel?: string;
}

export interface LiveHeaderProps {
  scene: LiveHeaderRecord;
  standingRhythm?: StandingRhythm;
  actorByName: (name: string) => RoadActor;
  phone: boolean;
  pin?: RecordPinControls;
  grid?: { shown: boolean; onShow: (shown: boolean) => void };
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
  outline?: LiveOutlineHeader;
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
  belowTitle,
  children,
}: {
  phone: boolean;
  enlargedText?: boolean;
  task?: boolean;
  outlined?: boolean;
  title: string;
  tools: ReactNode;
  belowTitle?: ReactNode;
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
      <div
        className={local.titleRow}
        data-phone-switch={belowTitle ? "" : undefined}
      >
        <h1 tabIndex={task ? -1 : undefined}>{title}</h1>
        {tools}
      </div>
      {belowTitle}
      {children}
    </header>
  );
}

function SegmentedControlIndicator({
  className,
  ...props
}: Omit<ComponentProps<typeof UiSegmentedControlIndicator>, "className"> & {
  className?: string;
}) {
  return (
    <UiSegmentedControlIndicator
      {...props}
      className={cx(local.viewIndicator, className)}
    />
  );
}

const bdi = (chunks: ReactNode) => <bdi>{chunks}</bdi>;

type TaskLiveStatus =
  | "Planned"
  | "Working"
  | "Quiet"
  | "Waiting on a person"
  | "To review"
  | "Done"
  | "Failed"
  | "Canceled"
  | "Returned"
  | "Declined";

const taskStatusKeys = {
  Planned: "ui.goalLive.liveHeader.statusPlanned",
  Working: "ui.goalLive.liveHeader.statusWorking",
  Quiet: "ui.goalLive.liveHeader.statusQuiet",
  "Waiting on a person": "ui.goalLive.liveHeader.statusWaiting",
  "To review": "ui.goalLive.liveHeader.statusToReview",
  Done: "ui.goalLive.liveHeader.statusDone",
  Failed: "ui.goalLive.liveHeader.statusFailed",
  Canceled: "ui.goalLive.liveHeader.statusCanceled",
  Returned: "ui.goalLive.liveHeader.statusReturned",
  Declined: "ui.goalLive.liveHeader.statusDeclined",
} as const satisfies Record<TaskLiveStatus, string>;

function LiveViewSwitch({
  phone,
  grid,
  outlined,
  setOutlined,
}: Pick<LiveHeaderProps, "grid" | "outlined" | "setOutlined"> & {
  phone?: boolean;
}) {
  const t = useTranslations();
  const indicator = useRef<HTMLSpanElement>(null);
  const [pointerRequest, setPointerRequest] = useState<{
    from: string;
    to: string;
  }>();
  const selected = grid?.shown ? "grid" : outlined ? "outline" : "canvas";
  const slide = pointerRequest?.to === selected;

  useEffect(() => {
    if (!pointerRequest || selected === pointerRequest.from) return;
    const transition = slide
      ? indicator.current?.getAnimations()[0]
      : undefined;
    const clear = () => {
      setPointerRequest((current) =>
        current === pointerRequest ? undefined : current,
      );
    };
    void (transition?.finished ?? Promise.resolve()).then(clear, clear);
  }, [pointerRequest, selected, slide]);

  return (
    <SegmentedControl
      className={grid ? local.viewSwitch : undefined}
      data-phone-switch={phone && grid ? "" : undefined}
      data-slide={slide ? "" : undefined}
      size="page-action"
      aria-label={t("ui.goalLive.liveHeader.showAs")}
      value={selected}
      onValueChange={(value, details) => {
        const pointer = ["mouse", "touch", "pen"].includes(details.source);
        const animate =
          grid &&
          pointer &&
          !prefersReducedMotion() &&
          !indicator.current?.closest('[data-motion="reduce"]');
        setPointerRequest(
          animate && value !== null && value !== selected
            ? { from: selected, to: value }
            : undefined,
        );
        if (value === "grid") {
          grid?.onShow(true);
        } else if (value === "canvas" || value === "outline") {
          grid?.onShow(false);
          setOutlined(value === "outline");
        }
      }}
    >
      {grid && <SegmentedControlIndicator ref={indicator} />}
      <SegmentedControlItem value="canvas">
        {t("ui.goalLive.liveHeader.canvas")}
      </SegmentedControlItem>
      <SegmentedControlItem value="outline">
        {t("ui.goalLive.liveHeader.outline")}
      </SegmentedControlItem>
      {grid && (
        <SegmentedControlItem value="grid">
          {t("ui.goalLive.liveHeader.grid")}
        </SegmentedControlItem>
      )}
    </SegmentedControl>
  );
}

function LiveHeaderTools({
  menuLabel,
  phone,
  pin,
  viewSwitch,
  liveHref,
  paused,
  setPaused,
  onHistory,
  onCopyLink,
  extraAction,
  extraMenu,
  extraSheet,
}: {
  menuLabel: string;
  phone: boolean;
  pin?: RecordPinControls;
  viewSwitch?: ReactNode;
  liveHref: string;
  paused: boolean;
  setPaused?: (paused: boolean) => void;
  onHistory: () => void;
  onCopyLink: (href: string) => void;
  extraAction?: { label: ReactNode; run: () => void; icon?: LucideIcon };
  extraMenu?: ReactNode;
  extraSheet?: ReactNode;
}) {
  const t = useTranslations();
  const desktopPin = !phone && pin;
  const trigger = (
    <IconButton
      size={phone ? "page-action" : "md"}
      icon={Ellipsis}
      label={menuLabel}
      data-live-menu=""
      data-testid="live-menu"
    />
  );
  const copyLink = () => {
    onCopyLink(liveHref);
  };
  const togglePaused =
    setPaused &&
    (() => {
      setPaused(!paused);
    });
  const pauseLabel = t(
    paused ? "ui.goalLive.liveHeader.resume" : "ui.goalLive.liveHeader.pause",
  );
  const sheetActions = (
    <>
      {extraSheet}
      <PhoneSheetAction
        icon={Copy}
        onClick={copyLink}
        data-testid="live-copy-link"
      >
        {t("ui.goalLive.liveHeader.copyLink")}
      </PhoneSheetAction>
      <PhoneSheetAction onClick={onHistory}>
        {t("ui.goalLive.liveHeader.history")}
      </PhoneSheetAction>
      {togglePaused && (
        <PhoneSheetAction onClick={togglePaused}>{pauseLabel}</PhoneSheetAction>
      )}
      {extraAction && (
        <PhoneSheetAction
          icon={extraAction.icon}
          onClick={extraAction.run}
          data-testid="live-extra-action"
        >
          <span>{extraAction.label}</span>
        </PhoneSheetAction>
      )}
    </>
  );
  return (
    <div className={local.viewTools} data-pin={desktopPin ? "" : undefined}>
      {viewSwitch}
      {desktopPin && <PinIconButton {...desktopPin} />}
      {phone ? (
        pin ? (
          <PinMoreSheet {...pin} trigger={trigger} actions={sheetActions} />
        ) : (
          <PhoneSheet>
            <PhoneSheetTrigger render={trigger} />
            <PhoneSheetContent title={menuLabel}>
              {sheetActions}
            </PhoneSheetContent>
          </PhoneSheet>
        )
      ) : (
        <Menu>
          <MenuTrigger render={trigger} />
          <MenuContent align="end">
            {extraMenu}
            <MenuItem onClick={onHistory}>
              {t("ui.goalLive.liveHeader.history")}
            </MenuItem>
            <MenuItem onClick={copyLink} data-testid="live-copy-link">
              {t("ui.goalLive.liveHeader.copyLink")}
            </MenuItem>
            {togglePaused && (
              <MenuItem onClick={togglePaused}>{pauseLabel}</MenuItem>
            )}
            {extraAction && (
              <MenuItem
                onClick={extraAction.run}
                data-testid="live-extra-action"
              >
                {extraAction.icon && <Icon icon={extraAction.icon} />}
                <span>{extraAction.label}</span>
              </MenuItem>
            )}
          </MenuContent>
        </Menu>
      )}
    </div>
  );
}

function CompactOutlineHeader({
  title,
  phone,
  outline,
  presence,
  readerPresence,
  tools,
  notice,
  rhythm,
  task,
}: {
  title: string;
  phone: boolean;
  outline: LiveOutlineHeader;
  presence?: readonly AvatarStackPerson[];
  readerPresence?: string;
  tools: ReactNode;
  notice?: ReactNode;
  rhythm?: ReactNode;
  task?: boolean;
}) {
  const t = useTranslations();
  if (phone) {
    return (
      <header
        className={local.compactHeader}
        data-phone=""
        data-phone-header=""
        data-outlined=""
        data-task-header={task ? "" : undefined}
      >
        <div className={local.compactPhoneBar}>
          {outline.backHref ? (
            <Link
              href={outline.backHref}
              onClick={outline.onBack}
              className={local.compactBackButton}
              aria-label={outline.backLabel ?? title}
            >
              <Icon icon={ArrowLeft} />
            </Link>
          ) : null}
          <h1
            className={local.compactPhoneTitle}
            data-phone-title=""
            tabIndex={-1}
            data-live-goal-status={!task ? "" : undefined}
          >
            {title}
          </h1>
          {tools}
        </div>
        {outline.alert && (
          <div className={local.compactPhoneStatus}>{outline.alert}</div>
        )}
        {notice}
        {rhythm}
      </header>
    );
  }
  return (
    <header
      className={local.compactHeader}
      data-outlined=""
      data-task-header={task ? "" : undefined}
    >
      <div className={local.compactInner}>
        {outline.backHref && outline.backLabel && (
          <Link
            href={outline.backHref}
            onClick={outline.onBack}
            className={local.backPath}
          >
            <Icon icon={ChevronLeft} />
            <span>{outline.backLabel}</span>
          </Link>
        )}
        <div className={local.titleRow}>
          <h1 tabIndex={-1} data-live-goal-status={!task ? "" : undefined}>
            {title}
          </h1>
          {tools}
        </div>
        {(outline.byline || Boolean(presence?.length) || readerPresence) && (
          <div className={local.compactByline}>
            {outline.byline && (
              <span className={local.compactBylineActor}>
                {outline.byline.actor.name && (
                  <RecordMark actor={outline.byline.actor} size="sm" badge />
                )}
                <span>
                  {outline.byline.text}
                  {readerPresence && ` · ${readerPresence}`}
                </span>
              </span>
            )}
            {Boolean(presence?.length) && (
              <AvatarStack
                people={presence ?? []}
                label={t("ui.goalLive.liveHeader.looking", {
                  number: presence?.length ?? 0,
                })}
              />
            )}
          </div>
        )}
        {notice}
        {rhythm}
      </div>
    </header>
  );
}

function GoalHeading({
  scene,
  standingRhythm,
  actorByName,
  phone,
  pin,
  grid,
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
  outline,
}: LiveHeaderProps) {
  const t = useTranslations();
  const [pursuitOpen, setPursuitOpen] = useState(false);
  const handoff = scene.pursuit === "unassigned" && !!scene.pursuitPrompt;
  const showControls = !loading && !handoff;
  const dropped = scene.endState === "dropped";
  const switchBelowTitle = phone && !!grid;
  const viewSwitch = showControls && (!phone || !!grid) && (
    <LiveViewSwitch
      phone={phone}
      grid={grid}
      outlined={outlined}
      setOutlined={setOutlined}
    />
  );
  const rhythmLine = !loading && standingRhythm && (
    <p className={local.rhythm}>
      <strong>{t("ui.goalLive.liveHeader.rhythm")}</strong>{" "}
      {[
        t("ui.goalLive.liveHeader.rhythmHeld", {
          held: standingRhythm.held,
          periods: standingRhythm.periods,
        }),
        ...standingRhythm.exceptions.map(({ period, state, detail }) =>
          state === "failed"
            ? detail
              ? t("ui.goalLive.liveHeader.rhythmFailedDetail", {
                  period,
                  detail,
                })
              : t("ui.goalLive.liveHeader.rhythmFailed", { period })
            : detail
              ? t("ui.goalLive.liveHeader.rhythmMissingDetail", {
                  period,
                  detail,
                })
              : t("ui.goalLive.liveHeader.rhythmMissing", { period }),
        ),
        standingRhythm.pace,
      ].join(" · ")}
    </p>
  );
  if (outlined && !grid?.shown && outline && !loading) {
    return (
      <CompactOutlineHeader
        title={scene.goal}
        phone={phone}
        outline={outline}
        readerPresence={scene.readerPresence}
        rhythm={rhythmLine}
        notice={
          notice || (
            <LiveViewNotice
              scene={scene}
              phone={phone}
              paused={paused}
              resume={() => {
                setPaused(false);
              }}
              history={onHistory}
            />
          )
        }
        tools={
          (showControls || scene.reopened) && (
            <LiveHeaderTools
              menuLabel={t("ui.goalLive.liveHeader.goalMenu")}
              phone={phone}
              pin={showControls && scene.liveHref ? pin : undefined}
              viewSwitch={phone ? undefined : viewSwitch}
              liveHref={scene.liveHref}
              paused={paused}
              setPaused={scene.ended ? undefined : setPaused}
              onHistory={onHistory}
              onCopyLink={onCopyLink}
              extraMenu={outline.extraMenu}
              extraSheet={
                <>
                  {outline.extraSheet}
                  {phone && grid && (
                    <PhoneSheetAction
                      onClick={() => {
                        grid.onShow(true);
                      }}
                    >
                      {t("ui.goalLive.liveHeader.grid")}
                    </PhoneSheetAction>
                  )}
                  {outline.onOpenCanvas && outline.mapLabel && (
                    <PhoneSheetAction onClick={outline.onOpenCanvas}>
                      {outline.mapLabel}
                    </PhoneSheetAction>
                  )}
                </>
              }
              extraAction={
                !scene.ended && scene.pursuit !== "unassigned"
                  ? {
                      label: t.rich("ui.goalLive.liveHeader.howToStop", {
                        agent: scene.agent,
                        v: bdi,
                      }),
                      run: onStop,
                    }
                  : undefined
              }
            />
          )
        }
      />
    );
  }
  const pursuitContent = (
    <>
      {scene.pursuit === "unassigned" ? (
        <p>{t("ui.goalLive.liveHeader.noAgent")}</p>
      ) : (
        <>
          <p>
            <CanvasActorTile actor={actorByName(scene.agent)} size={24} />{" "}
            <span>
              {t.rich("ui.goalLive.liveHeader.pursues", {
                agent: scene.agent,
                since: scene.since,
                strong: (chunks) => <strong>{chunks}</strong>,
                v: bdi,
                harness: () => (
                  <RecordHarness actor={actorByName(scene.agent)} />
                ),
              })}
            </span>
          </p>
          <p>
            <RecordMark actor={actorByName(scene.sponsor)} />{" "}
            <span>
              {t.rich("ui.goalLive.liveHeader.sponsors", {
                sponsor: scene.sponsor,
                agent: scene.agent,
                v: bdi,
                harness: () => (
                  <RecordHarness actor={actorByName(scene.sponsor)} />
                ),
              })}
            </span>
          </p>
        </>
      )}
      <p>
        <RecordMark actor={actorByName(scene.owner ?? scene.reader)} />{" "}
        <span>
          {scene.readerPresence
            ? t.rich("ui.goalLive.liveHeader.ownedByPresence", {
                owner: scene.owner ?? scene.reader,
                presence: scene.readerPresence,
                v: bdi,
                harness: () => (
                  <RecordHarness
                    actor={actorByName(scene.owner ?? scene.reader)}
                  />
                ),
              })
            : t.rich("ui.goalLive.liveHeader.ownedBy", {
                owner: scene.owner ?? scene.reader,
                v: bdi,
                harness: () => (
                  <RecordHarness
                    actor={actorByName(scene.owner ?? scene.reader)}
                  />
                ),
              })}
        </span>
      </p>
      {scene.round && (
        <p>
          <span>
            {scene.round.cap
              ? t.rich("ui.goalLive.liveHeader.roundCapped", {
                  round: String(scene.round.number),
                  cap: String(scene.round.cap),
                  agent: scene.agent,
                  age: scene.round.age,
                  due: scene.round.nextUpdate,
                  v: bdi,
                })
              : t("ui.goalLive.liveHeader.round", {
                  round: String(scene.round.number),
                  age: scene.round.age,
                  due: scene.round.nextUpdate,
                })}
          </span>
        </p>
      )}
      {scene.plan && (
        <div className={local.planSummary}>
          <p>
            <Link
              variant={"ink"}
              render={<button type="button" />}
              className={local.planLink}
              data-testid="live-open-plan"
              onClick={() => {
                setPursuitOpen(false);
                onPlan();
              }}
            >
              {t("ui.goalLive.liveHeader.planSummary", {
                rev: String(scene.plan.number),
                done: scene.plan.done,
                total: scene.plan.total,
                discovered: scene.plan.discovered,
                hasSince: scene.plan.discoveredSince ? "yes" : "no",
                since: scene.plan.discoveredSince
                  ? String(scene.plan.discoveredSince)
                  : "",
              })}
            </Link>
          </p>
          <div
            className={local.planProgress}
            role="img"
            aria-label={t("ui.goalLive.liveHeader.planBarLabel", {
              done: scene.plan.done,
              total: scene.plan.total,
            })}
          >
            <span
              style={{
                inlineSize:
                  String(
                    (scene.plan.done / Math.max(1, scene.plan.total)) * 100,
                  ) + "%",
              }}
            />
          </div>
          {scene.plan.progress && (
            <p>
              {t("ui.goalLive.liveHeader.planProgress", {
                underWay: scene.plan.progress.underWay,
                planned: scene.plan.progress.planned,
                failed: scene.plan.progress.failed,
                canceled: scene.plan.progress.canceled,
              })}
            </p>
          )}
          {scene.plan.liveExceptions?.slice(0, 4).map((exception) => (
            <p key={exception}>{exception}</p>
          ))}
          {scene.asks.length > 0 && (
            <p>
              {t("ui.goalLive.liveHeader.waitingOnYou", {
                count: scene.asks.length,
              })}
            </p>
          )}
          {scene.otherAsks?.length ? (
            <p>
              {t("ui.goalLive.liveHeader.waitingOnOthers", {
                count: scene.otherAsks.length,
              })}
            </p>
          ) : null}
        </div>
      )}
    </>
  );
  return (
    <LiveHeaderFrame
      phone={phone}
      enlargedText={enlargedText}
      title={scene.goal}
      belowTitle={switchBelowTitle && viewSwitch}
      tools={
        (showControls || scene.reopened) && (
          <LiveHeaderTools
            menuLabel={t("ui.goalLive.liveHeader.goalMenu")}
            phone={phone}
            pin={showControls && scene.liveHref ? pin : undefined}
            viewSwitch={switchBelowTitle ? undefined : viewSwitch}
            liveHref={scene.liveHref}
            paused={paused}
            setPaused={scene.ended ? undefined : setPaused}
            onHistory={onHistory}
            onCopyLink={onCopyLink}
            extraAction={
              !scene.ended && scene.pursuit !== "unassigned"
                ? {
                    label: t.rich("ui.goalLive.liveHeader.howToStop", {
                      agent: scene.agent,
                      v: bdi,
                    }),
                    run: onStop,
                  }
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
            {enlargedText ? (
              <details
                className={local.pursuit}
                open={pursuitOpen}
                onToggle={(event) => {
                  setPursuitOpen(event.currentTarget.open);
                }}
              >
                <summary data-testid="live-pursuit-plan">
                  {t("ui.goalLive.liveHeader.pursuitAndPlan")}{" "}
                  <Icon icon={ChevronDown} />
                </summary>
                {pursuitOpen && (
                  <div className={local.pursuitBody}>{pursuitContent}</div>
                )}
              </details>
            ) : (
              <Popover
                presentation={phone ? "sheet" : "popover"}
                open={pursuitOpen}
                onOpenChange={setPursuitOpen}
              >
                <PopoverTrigger
                  className={cx(local.detailTrigger, local.pursuitTrigger)}
                  data-testid="live-pursuit-plan"
                >
                  {t("ui.goalLive.liveHeader.pursuitAndPlan")}{" "}
                  <Icon icon={ChevronDown} />
                </PopoverTrigger>
                <PopoverContent
                  aria-label={t("ui.goalLive.liveHeader.pursuitAndPlan")}
                  sideOffset={10}
                  initialFocus="content"
                  className={local.detailPopoverContent}
                >
                  {pursuitContent}
                </PopoverContent>
              </Popover>
            )}
            {phone && showControls && !grid && (
              <Button
                variant="secondary"
                size="page-action"
                onClick={() => {
                  setOutlined(!outlined);
                }}
              >
                {t(
                  outlined
                    ? "ui.goalLive.liveHeader.canvas"
                    : "ui.goalLive.liveHeader.outline",
                )}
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
      {rhythmLine}
    </LiveHeaderFrame>
  );
}

export interface TaskLiveHeaderProps {
  task: {
    title: string;
    status: TaskLiveStatus;
    quietWords?: string;
    elapsed: string;
    attempt: number;
    terminal?: "done" | "failed" | "canceled";
    detail: ReactNode;
    presence?: readonly AvatarStackPerson[];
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
  outline?: LiveOutlineHeader;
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
  outline,
}: TaskLiveHeaderProps) {
  const t = useTranslations();
  if (outlined && outline && !loading) {
    return (
      <CompactOutlineHeader
        task
        title={task.title}
        phone={phone}
        outline={outline}
        presence={task.presence}
        notice={notice}
        tools={
          <LiveHeaderTools
            menuLabel={t("ui.goalLive.liveHeader.taskMenu")}
            phone={phone}
            pin={task.liveHref ? pin : undefined}
            viewSwitch={
              !phone && (
                <LiveViewSwitch outlined={outlined} setOutlined={setOutlined} />
              )
            }
            liveHref={task.liveHref}
            paused={paused}
            setPaused={setPaused}
            onHistory={onHistory}
            onCopyLink={onCopyLink}
            extraMenu={outline.extraMenu}
            extraSheet={
              <>
                {outline.extraSheet}
                {outline.onOpenCanvas && outline.mapLabel && (
                  <PhoneSheetAction onClick={outline.onOpenCanvas}>
                    {outline.mapLabel}
                  </PhoneSheetAction>
                )}
              </>
            }
            extraAction={
              onFullScreen && !phone
                ? {
                    label: t("ui.goalLive.liveHeader.fullScreen"),
                    run: onFullScreen,
                    icon: Maximize,
                  }
                : undefined
            }
          />
        }
      />
    );
  }
  return (
    <LiveHeaderFrame
      phone={phone}
      task
      outlined={outlined}
      title={task.title}
      tools={
        !loading && (
          <LiveHeaderTools
            menuLabel={t("ui.goalLive.liveHeader.taskMenu")}
            phone={phone}
            pin={task.liveHref ? pin : undefined}
            viewSwitch={
              !phone && (
                <LiveViewSwitch outlined={outlined} setOutlined={setOutlined} />
              )
            }
            liveHref={task.liveHref}
            paused={paused}
            setPaused={setPaused}
            onHistory={onHistory}
            onCopyLink={onCopyLink}
            extraAction={
              onFullScreen && !phone
                ? {
                    label: t("ui.goalLive.liveHeader.fullScreen"),
                    run: onFullScreen,
                    icon: Maximize,
                  }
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
            <strong>{task.quietWords ?? t(taskStatusKeys[task.status])}</strong>
            {task.elapsed && <span>{task.elapsed}</span>}
            {task.attempt >= 2 && (
              <span>
                {t("ui.goalLive.liveHeader.attempt", {
                  attempt: String(task.attempt),
                })}
              </span>
            )}
          </p>
          <Popover presentation={phone ? "sheet" : "popover"}>
            <PopoverTrigger className={local.detailTrigger}>
              {t("ui.goalLive.liveHeader.taskDetails")}{" "}
              <Icon icon={ChevronDown} />
            </PopoverTrigger>
            <PopoverContent
              aria-label={t("ui.goalLive.liveHeader.taskDetails")}
              sideOffset={10}
              initialFocus="content"
              className={local.detailPopoverContent}
            >
              {task.detail}
            </PopoverContent>
          </Popover>
          {Boolean(task.presence?.length) && (
            <AvatarStack
              people={task.presence ?? []}
              label={t("ui.goalLive.liveHeader.looking", {
                number: task.presence?.length ?? 0,
              })}
            />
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
  const t = useTranslations();
  const words = paused
    ? t("ui.goalLive.liveHeader.paused")
    : scene.availability;
  if (!words) return null;

  const destination = paused ? undefined : scene.availabilityAction;
  const historyAvailable =
    scene.surface === "archived" || scene.surface === "removed";
  const action = paused
    ? { label: t("ui.goalLive.liveHeader.resume"), run: resume }
    : historyAvailable
      ? { label: t("ui.goalLive.liveHeader.viewHistory"), run: history }
      : undefined;
  return (
    <div
      className={local.noticeLine}
      data-live-notice=""
      data-phone={phone || undefined}
    >
      {!paused && scene.surface === "read-only" ? (
        <CapabilityLine cause="read-only">{words}</CapabilityLine>
      ) : (
        <Notice role="status">{words}</Notice>
      )}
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
