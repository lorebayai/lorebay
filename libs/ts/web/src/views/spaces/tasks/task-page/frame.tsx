import { personInitials } from "@lorebay/ui/person-initials";
import { useTranslations } from "#translator";
import type { Translate } from "@lorebay/ui/messages";
import { Link, type LinkProps } from "@lorebay/ui/link";
import {
  allowedRouteHref,
  followRouteLink,
  type SceneNavigation,
} from "../../../../shell/route-navigation";
import { Avatar, AvatarFallback } from "@lorebay/ui/avatar";
import { CheckPip, CheckPipsTrack } from "@lorebay/ui/check-pips";
import { HarnessLogo } from "@lorebay/ui/harness-logo";
import { personLabel } from "@lorebay/ui/person-label";
import { StatusLine } from "@lorebay/ui/status-line";
import { Tile } from "@lorebay/ui/tile";
import {
  Check,
  Circle,
  CircleDashed,
  CircleDot,
  Clock,
  PackageCheck,
  Undo2,
  X,
} from "lucide-react";
import {
  createContext,
  useContext,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";
import type { CheckState, Scene, TaskActor, Tested, Tone } from "./model";
import css from "./frame.module.css";

const actorTints = { 1: "tint-1", 2: "tint-2", 3: "tint-3" } as const;

export const TaskActors = createContext<Readonly<Record<string, TaskActor>>>(
  {},
);

export function useTaskActor(name: string) {
  return useContext(TaskActors)[name];
}

export function Mark({
  name,
  bareName,
  harness,
  size = "sm",
}: {
  name: string;
  bareName?: string;
  harness?: string;
  size?: "xs" | "sm" | "md" | "lg" | "xl";
}) {
  const actor = useTaskActor(name);
  const isAgent = bareName !== undefined || actor?.agent;
  const initial = personInitials(
    bareName ?? actor?.initials ?? name,
    1,
  ).toUpperCase();
  const baseSize = size === "xl" ? "lg" : size;
  const shape = isAgent ? (
    <Tile
      size={baseSize}
      letter={initial}
      tone={actorTints[actor?.tint ?? 1]}
      className={
        size === "lg" || size === "xl" ? css[`mark-${size}`] : undefined
      }
      aria-hidden="true"
    />
  ) : (
    <Avatar
      size={baseSize}
      className={
        size === "lg" || size === "xl" ? css[`mark-${size}`] : undefined
      }
      aria-hidden="true"
    >
      <AvatarFallback>{initial}</AvatarFallback>
    </Avatar>
  );
  if (!harness || !isAgent) return shape;
  return (
    <span className={css.markWrap} data-size={size} aria-hidden="true">
      {shape}
      <span className={css.markBadge} data-size={size}>
        <HarnessLogo
          harness={harness}
          namedBy={bareName ?? actor?.initials ?? name}
          presentation="nested"
        />
      </span>
    </span>
  );
}

export function Name({
  name,
  bareName,
  label = name,
  harness,
}: {
  name: string;
  bareName?: string;
  label?: string;
  harness?: string;
}) {
  const actor = useTaskActor(name);
  if (!harness) return <bdi>{label}</bdi>;
  return (
    <bdi className={css.name}>
      {label}
      <span className={css.tool}>
        {/* A word joiner keeps the logo off a line of its own. */}
        {"\u2060"}
        <HarnessLogo
          harness={harness}
          namedBy={bareName ?? actor?.initials ?? label}
          presentation="nested"
        />
      </span>
    </bdi>
  );
}

export function StepsLine({
  agent,
  done,
  total,
}: {
  agent: string;
  done: number;
  total: number;
}) {
  const t = useTranslations();
  return (
    <p>
      {t.rich("web.tasks.taskPage.agentSteps", {
        agent,
        done,
        total,
        bdi: (chunks) => <bdi>{chunks}</bdi>,
      })}
    </p>
  );
}

export function forWhom(
  t: Translate,
  { sponsor, sponsorFormer, viewer }: Scene,
) {
  return sponsor === viewer
    ? t("web.tasks.taskPage.you")
    : personLabel(t, { name: sponsor, former: sponsorFormer });
}

export function Who({
  name,
  words,
  size,
  harness,
}: {
  name: string;
  harness?: string;
  words?: ReactNode;
  size?: "xs" | "sm" | "md";
}) {
  return (
    <span className={css.who}>
      <Mark name={name} size={size} />
      <span>{words ?? <Name name={name} harness={harness} />}</span>
    </span>
  );
}

const icons: Record<Tone, typeof Check> = {
  wait: Clock,
  new: Circle,
  live: CircleDot,
  ok: Check,
  risk: Undo2,
  off: X,
  quiet: CircleDashed,
  sent: PackageCheck,
};

const tints: Partial<Record<Tone, "off" | "risk" | "on">> = {
  off: "off",
  risk: "risk",
  ok: "on",
};

export function TaskStatus({
  scene,
  verdict,
  action,
  phone,
  scopeKey,
}: {
  scene: Scene;
  verdict?: ReactNode;
  action?: ReactNode;
  phone?: boolean;
  scopeKey?: string;
}) {
  const t = useTranslations();
  const [open, setOpen] = useState(false);
  const long = !verdict && scene.why.length > 160;
  const line = useRef<HTMLDivElement>(null);
  const before = useRef({ scopeKey, why: scene.why, height: 0 });

  useLayoutEffect(() => {
    const element = line.current;
    if (!element) return;
    if (before.current.scopeKey !== scopeKey) {
      before.current.scopeKey = scopeKey;
      before.current.why = scene.why;
      element.style.minBlockSize = "";
    } else if (before.current.why !== scene.why) {
      before.current.why = scene.why;
      if (element.offsetHeight < before.current.height) {
        element.style.minBlockSize = `${String(before.current.height)}px`;
      }
    }
    before.current.height = element.offsetHeight;
  }, [scopeKey, scene.why]);

  useEffect(() => {
    const element = line.current;
    if (!element) return;
    let width = element.offsetWidth;
    const watch = new ResizeObserver(() => {
      if (element.offsetWidth !== width) {
        width = element.offsetWidth;
        element.style.minBlockSize = "";
      }
      before.current.height = element.offsetHeight;
    });
    watch.observe(element);
    return () => {
      watch.disconnect();
    };
  }, []);

  return (
    <div ref={line} className={css.status} data-task-status="" tabIndex={-1}>
      <StatusLine
        phone={phone}
        icon={icons[scene.tone]}
        mark={scene.face ? <Mark name={scene.face} /> : undefined}
        word={scene.word}
        tone={tints[scene.tone] ?? "quiet"}
        reason={
          <span className={verdict ? css.verdictLine : undefined}>
            <span
              className={css.why}
              data-clamped={(long && !open) || undefined}
            >
              {verdict ??
                (scene.statusBy ? (
                  <Who name={scene.statusBy} words={scene.why} />
                ) : (
                  scene.why
                ))}
            </span>
            {long && (
              <button
                type="button"
                className={css.more}
                aria-expanded={open}
                onClick={() => {
                  setOpen(!open);
                }}
              >
                {open
                  ? t("web.tasks.taskPage.showLess")
                  : t("web.tasks.taskPage.showAll")}
              </button>
            )}
            {action}
          </span>
        }
      />
    </div>
  );
}

const checkOrder: readonly CheckState[] = [
  "passed",
  "claimed",
  "failed",
  "unchecked",
];

export function Pips({ items }: { items: readonly Tested[] }) {
  return (
    <CheckPipsTrack
      variant="task"
      states={checkOrder.flatMap((state) =>
        items
          .filter((item) => item.state === state)
          .map(() => (state === "claimed" ? ("says" as const) : state)),
      )}
    />
  );
}

export function Disc({ state }: { state: CheckState }) {
  return <CheckPip state={state === "claimed" ? "says" : state} size="md" />;
}

export const TaskNavigation = createContext<SceneNavigation | undefined>(
  undefined,
);

export function TaskLink({
  href: address,
  onClick,
  render,
  "aria-label": label,
  "aria-labelledby": labelledBy,
  ...props
}: LinkProps) {
  const scope = useContext(TaskNavigation);
  if (!address) {
    return render ? (
      <Link
        {...props}
        render={render}
        onClick={onClick}
        aria-label={label}
        aria-labelledby={labelledBy}
      />
    ) : (
      <Link {...props} render={<span />} onClick={onClick} />
    );
  }
  const href =
    scope &&
    allowedRouteHref(
      scope.webBase ?? "",
      scope.navigation,
      address,
      undefined,
      { spaceId: scope.spaceId },
    );
  if (!href) return <Link {...props} render={<span />} />;
  return (
    <Link
      {...props}
      render={render}
      href={href}
      aria-label={label}
      aria-labelledby={labelledBy}
      onClick={(event) => {
        onClick?.(event);
        followRouteLink(event, href, scope.navigation.onNavigate);
      }}
    />
  );
}
