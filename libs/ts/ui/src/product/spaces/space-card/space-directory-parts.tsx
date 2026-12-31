"use client";

import { useTranslations } from "#translator";
import { useFormats } from "../../../format";
import { Link } from "../../../primitives/link";
import {
  Avatar,
  AvatarFallback,
  AvatarStack,
} from "../../../primitives/avatar";
import { Button } from "../../../primitives/button";
import { Tile } from "../../../primitives/tile";
import {
  Archive,
  BookOpen,
  Check,
  ChevronRight,
  CircleDashed,
  Coins,
  Flag,
  Layers,
  LockKeyhole,
  Pause,
  Tag,
  Wrench,
  X,
  type LucideIcon,
} from "lucide-react";
import {
  healthCounts,
  type Health,
  type DirectorySpace as Space,
} from "./space-directory-model";
import { personInitials } from "../../shared/person-initials";
import css from "./space-directory-parts.module.css";

const icons: Record<string, LucideIcon> = {
  book: BookOpen,
  coins: Coins,
  flag: Flag,
  lock: LockKeyhole,
  tag: Tag,
  wrench: Wrench,
};
const tones = { 1: "tint-1", 2: "tint-2", 3: "tint-3" } as const;

export function SpaceTile({ space, large }: { space: Space; large?: boolean }) {
  return (
    <Tile
      icon={icons[space.icon] ?? Layers}
      tone={tones[space.tint]}
      size={large ? "lg" : "md"}
    />
  );
}

export function SpaceIdentity({
  space,
  onOpen,
  large,
  plain = false,
}: {
  space: Space;
  onOpen: (space: Space) => void;
  large?: boolean;
  plain?: boolean;
}) {
  const t = useTranslations();
  const Title = plain ? "h2" : "h3";
  return (
    <div className={css.identity}>
      <SpaceTile space={space} large={large} />
      <div className={css.identityText}>
        <Title>
          <Link
            className={css.name}
            variant="ink"
            href={space.href}
            onClick={(event) => {
              if (
                event.metaKey ||
                event.altKey ||
                event.shiftKey ||
                event.ctrlKey
              )
                return;
              event.preventDefault();
              onOpen(space);
            }}
          >
            <bdi>{space.name}</bdi>
            <ChevronRight className={css.chevron} aria-hidden="true" />
          </Link>
        </Title>
        {!plain && (
          <>
            {space.archived ? (
              <ArchiveCredit space={space} />
            ) : space.visibility === "Private" ? (
              <p className={css.visibility}>
                <LockKeyhole size={14} aria-hidden="true" />
                {t("ui.spaces.directory.private")}
              </p>
            ) : null}
            {(space.joined || space.visibility === "Open") && space.about && (
              <p>{space.about}</p>
            )}
          </>
        )}
      </div>
    </div>
  );
}

export function ArchiveCredit({ space }: { space: Space }) {
  const t = useTranslations();
  if (!space.archived) return null;
  const { by, date } = space.archived;
  return (
    <p className={css.archive}>
      <Archive size={14} aria-hidden="true" />
      <span>
        {by
          ? t("ui.spaces.directory.archivedBy")
          : t("ui.spaces.directory.archived")}
      </span>
      {by && (
        <span className={css.actor}>
          <Avatar size="xs" aria-hidden="true">
            <AvatarFallback>{personInitials(by)}</AvatarFallback>
          </Avatar>
          <span>
            <bdi>{by}</bdi>
          </span>
        </span>
      )}
      {date && (
        <span className={css.chronology}>
          · {date.replaceAll(" ", "\u00a0")}
        </span>
      )}
    </p>
  );
}

export function PeopleFacts({
  space,
  faces,
  className,
  disclose = false,
}: {
  space: Space;
  faces?: boolean;
  className?: string;
  disclose?: boolean;
}) {
  const t = useTranslations();
  if (space.people === undefined || space.agents === undefined) return null;
  const names = faces ? (space.faces ?? []) : [];
  // The stack opens a list of the people, so it takes all of their names.
  const listed = disclose && names.length > 0 && names.length >= space.people;
  const peopleText = t("ui.spaceParts.directory.personCount", {
    count: space.people,
  });
  return (
    <div className={[css.people, className].filter(Boolean).join(" ")}>
      {listed ? (
        <AvatarStack
          people={names.map((name, index) => ({
            // Two people may share a name.
            id: `${String(index)}-${name}`,
            name,
            initials: personInitials(name),
          }))}
          label={t("ui.spaceParts.directory.peopleInSpace", {
            space: `\u2068${space.name}\u2069`,
          })}
          summary={peopleText}
        />
      ) : (
        names.length > 0 && (
          <span className={css.faces} aria-hidden="true">
            {names.slice(0, 4).map((name, index) => (
              <Avatar key={`${String(index)}-${name}`} size="sm">
                <AvatarFallback>{personInitials(name)}</AvatarFallback>
              </Avatar>
            ))}
          </span>
        )
      )}
      <span className={css.peopleCounts}>
        {!listed && <span>{peopleText}</span>}
        {space.agents > 0 && (
          <span>
            {t("ui.spaceParts.directory.agentCount", { count: space.agents })}
          </span>
        )}
      </span>
    </div>
  );
}

export function SpaceSignal({ space }: { space: Space }) {
  const t = useTranslations();
  if (!space.waiting && !space.changed) return null;
  return (
    <p className={css.signal}>
      {space.changed && (
        <span>
          <i data-dot="changed" aria-hidden="true" />
          {t("ui.spaces.directory.changedSinceLooked")}
        </span>
      )}
      {space.waiting > 0 && (
        <span>
          <i data-dot="waiting" aria-hidden="true" />
          {t("ui.spaces.directory.waitingCount", { count: space.waiting })}
        </span>
      )}
    </p>
  );
}

export function SpaceHolding({
  space,
  className,
}: {
  space: Space;
  className?: string;
}) {
  const t = useTranslations();
  if (!space.entries) return null;
  return (
    <div className={[css.holding, className].filter(Boolean).join(" ")}>
      <BookOpen size={24} aria-hidden="true" />
      <p>
        {t.rich("ui.spaces.directory.knowledgeCount", {
          count: space.entries,
          dot: (chunks) => (
            <span className={css.dot} aria-hidden="true">
              {chunks}
            </span>
          ),
        })}
      </p>
    </div>
  );
}

const markIcons: Partial<Record<Health, LucideIcon>> = {
  "off-track": X,
  blocked: Pause,
  "on-track": Check,
  proposed: CircleDashed,
};

function HealthMark({
  health,
  boxed = false,
}: {
  health: Health;
  boxed?: boolean;
}) {
  const Icon = markIcons[health];
  return (
    <span
      className={css.mark}
      data-health={health}
      data-boxed={boxed || undefined}
      aria-hidden="true"
    >
      {Icon ? (
        <Icon strokeWidth={2.25} />
      ) : (
        <span className={css.punctuation}>
          {health === "at-risk" ? "!" : "?"}
        </span>
      )}
    </span>
  );
}

const healthCountKeys = {
  "off-track": "ui.spaces.directory.healthOffTrack",
  blocked: "ui.spaces.directory.healthBlocked",
  "at-risk": "ui.spaces.directory.healthAtRisk",
  "update-missing": "ui.spaces.directory.healthUpdateMissing",
  "on-track": "ui.spaces.directory.healthOnTrack",
  proposed: "ui.spaces.directory.healthProposed",
} as const satisfies Record<Health, string>;

export function HealthFigure({
  goals,
  total = goals.length,
  mode = "marks",
  className,
}: {
  goals: readonly Health[];
  total?: number;
  mode?: "marks" | "bar" | "counts";
  className?: string;
}) {
  const t = useTranslations();
  const fmt = useFormats();
  const counts = healthCounts(goals);
  const showTotal =
    mode === "marks" || (mode === "bar" && total !== goals.length);
  if (!counts.length && (!showTotal || !total)) return null;

  return (
    <div
      className={[css.figure, className].filter(Boolean).join(" ")}
      data-figure={mode}
    >
      {showTotal && (
        <div className={css.plot}>
          <p className={css.goalTotal}>
            {t.rich("ui.spaces.directory.goalCount", {
              number: total,
              count: fmt.number(total),
              b: (chunks) => <strong>{chunks}</strong>,
            })}
          </p>
          {mode === "marks" &&
            counts.length > 0 &&
            (goals.length <= 40 ? (
              <div className={css.cells} aria-hidden="true">
                {counts.flatMap(({ health, total }) =>
                  Array.from({ length: total }, (_, index) => (
                    <HealthMark
                      health={health}
                      boxed
                      key={`${health}-${String(index)}`}
                    />
                  )),
                )}
              </div>
            ) : (
              <HealthBar counts={counts} />
            ))}
        </div>
      )}
      {mode === "bar" && counts.length > 0 && <HealthBar counts={counts} />}
      {counts.length > 0 && (
        <ul
          className={css.counts}
          aria-label={t("ui.spaces.directory.goalsByHealth")}
        >
          {counts.map(({ health, total }) => (
            <li key={health}>
              <HealthMark health={health} />
              <span>
                {t.rich(healthCountKeys[health], {
                  number: total,
                  count: fmt.number(total),
                  b: (chunks) => <strong>{chunks}</strong>,
                })}
              </span>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}

function HealthBar({ counts }: { counts: ReturnType<typeof healthCounts> }) {
  return (
    <div className={css.bar} aria-hidden="true">
      {counts.map(({ health, total }) => (
        <span key={health} data-health={health} style={{ flexGrow: total }} />
      ))}
    </div>
  );
}

const helpOrder = [
  "off-track",
  "at-risk",
  "blocked",
  "update-missing",
] as const satisfies readonly Health[];

const helpCountKeys = {
  "off-track": "ui.spaces.directory.helpOffTrack",
  "at-risk": "ui.spaces.directory.helpAtRisk",
  blocked: "ui.spaces.directory.helpBlocked",
  "update-missing": "ui.spaces.directory.helpUpdateMissing",
} as const satisfies Record<(typeof helpOrder)[number], string>;

const helpShortKeys = {
  "off-track": "ui.spaces.directory.helpOffTrackShort",
  "at-risk": "ui.spaces.directory.helpAtRiskShort",
  blocked: "ui.spaces.directory.helpBlockedShort",
  "update-missing": "ui.spaces.directory.helpUpdateMissingShort",
} as const satisfies Record<(typeof helpOrder)[number], string>;

export function GoalHelpWords({
  goals,
  phone = false,
  className,
}: {
  goals: readonly Health[];
  phone?: boolean;
  className?: string;
}) {
  const t = useTranslations();
  const fmt = useFormats();
  const counts = helpOrder
    .map((health) => ({
      health,
      total: goals.filter((goal) => goal === health).length,
    }))
    .filter(({ total }) => total > 0);
  if (counts.length === 0) return null;
  const shown = phone ? counts.slice(0, 1) : counts;
  const dotHealth = shown[0]?.health;
  const parts = shown.map(({ health, total }) =>
    phone
      ? t(helpShortKeys[health])
      : t(helpCountKeys[health], { count: total }),
  );
  return (
    <span
      className={[css.helpWords, className].filter(Boolean).join(" ")}
      data-health={dotHealth}
    >
      <i className={css.helpDot} aria-hidden="true" />
      <span>{fmt.list(parts, "comma")}</span>
    </span>
  );
}

export function WaitingBadge({
  count,
  className,
}: {
  count: number;
  className?: string;
}) {
  const t = useTranslations();
  if (count <= 0) return null;
  return (
    <span
      className={[css.waitingBadge, className].filter(Boolean).join(" ")}
      aria-label={t("ui.spaces.directory.waitingCount", { count })}
    >
      {count}
    </span>
  );
}

export function JoinableRow({
  space,
  release,
  phone,
  onOpen,
  onJoin,
  joinDisabled,
  joinDescriptionId,
}: {
  space: Space;
  release: 0 | 1;
  phone: boolean;
  onOpen: (space: Space) => void;
  onJoin?: () => void;
  joinDisabled?: boolean;
  joinDescriptionId?: string;
}) {
  const t = useTranslations();
  const discoverable = !space.joined;
  const privateSpace = space.visibility === "Private";
  const wrappedName = `\u2068${space.name}\u2069`;
  return (
    <li className={css.joinableRow} data-release={release}>
      <SpaceIdentity space={space} onOpen={onOpen} plain={release === 0} />
      {release === 1 && !privateSpace && <PeopleFacts space={space} />}
      {discoverable && onJoin && (
        <Button
          size={phone ? "touch" : "lg"}
          disabled={joinDisabled}
          aria-describedby={joinDescriptionId}
          variant="secondary"
          className={css.join}
          aria-label={
            privateSpace
              ? t("ui.spaces.directory.joinAsOwnerLabel", {
                  space: wrappedName,
                })
              : t("ui.spaces.directory.joinLabel", { space: wrappedName })
          }
          onClick={onJoin}
        >
          {privateSpace
            ? t("ui.spaces.directory.joinAsOwner")
            : t("ui.spaces.directory.join")}
        </Button>
      )}
    </li>
  );
}
