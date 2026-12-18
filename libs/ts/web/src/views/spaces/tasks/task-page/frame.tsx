import { Link, type LinkProps } from "@lorebay/ui/link";
import {
  allowedRouteHref,
  followRouteLink,
  type SceneNavigation,
} from "../../../../shell/route-navigation";
import { Avatar, AvatarFallback } from "@lorebay/ui/avatar";
import { CheckPip, CheckPipsTrack } from "@lorebay/ui/check-pips";
import { HarnessLogo } from "@lorebay/ui/harness-logo";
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
  Fragment,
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
  size = "sm",
}: {
  name: string;
  size?: "xs" | "sm" | "md" | "lg";
}) {
  const actor = useTaskActor(name);
  const initial = Array.from(actor?.initials ?? name)[0] ?? "";
  return actor?.agent || actor?.harness ? (
    <Tile
      size={size}
      letter={initial}
      tone={actorTints[actor.tint ?? 1]}
      aria-hidden="true"
    />
  ) : (
    <Avatar size={size} aria-hidden="true">
      <AvatarFallback>{initial}</AvatarFallback>
    </Avatar>
  );
}

export function Name({ name, label = name }: { name: string; label?: string }) {
  const harness = useTaskActor(name)?.harness;
  if (!harness) return <>{label}</>;
  const lastSpace = label.lastIndexOf(" ");
  return (
    <>
      {label.slice(0, lastSpace + 1)}
      <span className={css.name}>
        {label.slice(lastSpace + 1)}
        <HarnessLogo harness={harness} presentation="nested" />
      </span>
    </>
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
  return (
    <p>
      <Name name={agent} />
      ’s steps · {done} of {total}
    </p>
  );
}

export function Named({ children }: { children: string }) {
  const actors = useContext(TaskActors);
  const names = Object.keys(actors).filter((name) => actors[name]?.harness);
  if (!names.length) return <>{children}</>;
  const matches = names
    .sort((a, b) => b.length - a.length)
    .map((name) => name.replace(/[.*+?^${}()|[\]\\]/g, "\\$&"))
    .join("|");
  const words = children.split(
    new RegExp(`(?<![\\p{L}\\p{N}])(${matches})(?![\\p{L}\\p{N}’'])`, "gu"),
  );
  return (
    <>
      {words.map((part, index) => (
        <Fragment key={index}>
          {index % 2 ? <Name name={part} /> : part}
        </Fragment>
      ))}
    </>
  );
}

export function forWhom({ sponsor, viewer }: Scene) {
  return sponsor === viewer ? "you" : sponsor;
}

export function Who({
  name,
  words,
  size,
}: {
  name: string;
  words?: ReactNode;
  size?: "xs" | "sm" | "md";
}) {
  return (
    <span className={css.who}>
      <Mark name={name} size={size} />
      <span>{words ?? <Name name={name} />}</span>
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
  phone,
  scopeKey,
}: {
  scene: Scene;
  verdict?: ReactNode;
  phone?: boolean;
  scopeKey?: string;
}) {
  const [open, setOpen] = useState(false);
  const long = scene.why.length > 160;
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
          <span className={css.reasonWrap}>
            <span
              className={css.why}
              data-clamped={(long && !open) || undefined}
            >
              {scene.statusBy ? (
                <Who
                  name={scene.statusBy}
                  words={verdict ?? <Named>{scene.why}</Named>}
                />
              ) : (
                <Named>{scene.why}</Named>
              )}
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
                {open ? "Show less" : "Show all"}
              </button>
            )}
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
  ...props
}: LinkProps) {
  const scope = useContext(TaskNavigation);
  if (!address)
    return <Link {...props} render={render ?? <span />} onClick={onClick} />;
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
      onClick={(event) => {
        onClick?.(event);
        followRouteLink(event, href, scope.navigation.onNavigate);
      }}
    />
  );
}
