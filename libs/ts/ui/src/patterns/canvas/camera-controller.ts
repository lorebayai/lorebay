export interface Point {
  x: number;
  y: number;
}
export interface Box extends Point {
  w: number;
  h: number;
}
export interface Span {
  id: string;
  x: number;
  w: number;
}
/** One zoom level's world. Every level has the same spans, so a spot can move between levels. */
export interface Plane {
  box: Box;
  spans: readonly Span[];
  fit: "all" | "height";
  min: number;
  max: number;
}
export interface Insets {
  top: number;
  right: number;
  bottom: number;
  left: number;
}

interface Run {
  from: number;
  to: number;
}

/** Where the view opens: a span, and how far across the view its middle sits. */
export interface Home {
  span: string;
  at: number;
  /** Opens on whole spans, as many as fit before the home span. */
  snap?: boolean;
  /** The span that should show whole after the home span. */
  flush?: string;
  /** Where it may be cut when it can't, nearest first. */
  cuts?: readonly number[];
  /** A span to open on instead, the first time. */
  open?: string;
}

/** How far a level stretches before the next one takes over. */
const stretch = 1.5;
const readable = 0.92;
const coastSeconds = 0.34;
const settleResponse = 0.34;
const flyResponse = 0.5;
const reducedMotionQuery = "(prefers-reduced-motion: reduce)";

const clamp = (value: number, low: number, high: number) =>
  Math.min(Math.max(value, low), high);
/** Text drawn between two pixels blurs, so a view at rest stands on whole ones. */
const whole = ({ x, y }: Point): Point => ({
  x: Math.round(x),
  y: Math.round(y),
});
const soft = (over: number, size: number) =>
  (over * size * 0.55) / (size + 0.55 * Math.abs(over));

class Spring {
  velocity = 0;
  constructor(
    public value: number,
    public target: number,
    public response: number,
  ) {}
  step(dt: number) {
    const w = (2 * Math.PI) / this.response;
    const distance = this.value - this.target;
    const c = this.velocity + w * distance;
    const e = Math.exp(-w * dt);
    this.value = this.target + (distance + c * dt) * e;
    this.velocity = (this.velocity - w * c * dt) * e;
  }
  get still() {
    return (
      Math.abs(this.value - this.target) < 0.3 && Math.abs(this.velocity) < 6
    );
  }
}

type Motion =
  | { kind: "coast"; vx: number; vy: number }
  | {
      kind: "spring";
      q: Point;
      x: Spring;
      y: Spring;
      s: Spring;
      settleScale?: boolean;
      done?: () => void;
    };

type ZoomChange =
  | { level: number; fit: true }
  | {
      level: number;
      fit: false;
      point: Point;
      span: string;
      fraction: number;
      y: number;
      relative: number;
      settle: boolean;
    };

const emptyPlane: Plane = {
  box: { x: 0, y: 0, w: 1, h: 1 },
  spans: [],
  fit: "all",
  min: 1,
  max: 1,
};

interface Hooks {
  onLevel: (level: number) => void;
  onFrame: (camera: Camera) => void;
  onNow: () => void;
}

export class Camera {
  x = 0;
  y = 0;
  s = 1;
  level = 1;
  shortcuts = true;
  view = { w: 0, h: 0 };
  insets: Insets = { top: 0, right: 0, bottom: 0, left: 0 };
  /** How far past its end the plane may be moved, for a card that needs the room. */
  slack = 0;
  planes: readonly Plane[] = [];
  home: Home = { span: "", at: 0.5 };
  /** Set once a person has moved the view; a resize then keeps their place. */
  touched = false;
  private motion: Motion | null = null;
  private crossfade?: Animation;
  private zoomChange?: ZoomChange;
  private frame = 0;
  private last = 0;
  private motionStarted = 0;
  private pointers = new Map<number, Point>();
  private drag: {
    at: Point;
    from: Point;
    moved: boolean;
    caught: boolean;
    settleScale: boolean;
    samples: { t: number; p: Point }[];
  } | null = null;
  private pinch: { gap: number; mid: Point } | null = null;
  private suppressClick = false;
  private idle = 0;
  private motionPreference = matchMedia(reducedMotionQuery);

  constructor(
    readonly stage: HTMLElement,
    private world: HTMLElement,
    private hooks: Hooks,
  ) {}

  get plane() {
    return this.planes[this.level] ?? this.planes[0] ?? emptyPlane;
  }
  get reduced() {
    return (
      this.motionPreference.matches ||
      document.documentElement.dataset.motion === "reduce"
    );
  }
  /** The free part of the stage, inside what floats over it. */
  get frameBox(): Box {
    const { top, right, bottom, left } = this.insets;
    return {
      x: left,
      y: top,
      w: Math.max(60, this.view.w - left - right),
      h: Math.max(60, this.view.h - top - bottom),
    };
  }
  private natural(level: number) {
    const plane = this.planes[level] ?? this.plane;
    const free = this.frameBox;
    const all = free.w / plane.box.w;
    const across = plane.fit === "all" || all >= 0.88 ? all : Infinity;
    return clamp(Math.min(across, free.h / plane.box.h), plane.min, plane.max);
  }
  base(level = this.level) {
    return this.opening(level)?.s ?? this.natural(level);
  }
  /** The run of whole spans the view opens on: from as early as fits, to the end of what comes next. */
  private opening(level: number): (Point & { s: number }) | null {
    const { span: id, flush, cuts = [], snap } = this.home;
    const plane = this.planes[level] ?? this.plane;
    const { spans } = plane;
    const at = spans.findIndex((span) => span.id === id);
    const homeSpan = spans[at];
    if (!snap || plane.fit === "all" || !homeSpan) return null;
    const free = this.frameBox;
    const room = free.x + free.w;
    const edge = spans.find((span) => span.id === flush) ?? homeSpan;
    const natural = this.natural(level);
    const least = Math.min(natural, readable);
    const end = edge.x + edge.w;
    const parts =
      edge === spans[at] ? [] : cuts.toReversed().map((cut) => edge.x + cut);
    const run = (from: number, to: number) => {
      const start = spans[from];
      return start && room / (to - start.x) >= least ? { from, to } : undefined;
    };
    const first = <T>(list: readonly T[], each: (item: T) => Run | undefined) =>
      list.map(each).find((found) => found);
    const found =
      first([...spans.keys()].slice(0, at), (from) => run(from, end)) ??
      first(parts, (to) => run(at - 1, to)) ??
      run(at, end) ??
      first(parts, (to) => run(at, to));
    if (!found) return null;
    const start = spans[found.from]?.x ?? plane.box.x;
    const s = Math.min(natural, room / (found.to - start));
    // Part of what comes next ends at the edge, so nothing half shown follows it.
    const x =
      found.to !== end
        ? room - found.to * s
        : found.from
          ? -start * s
          : Infinity;
    return { s, x, y: 0 };
  }
  toWorld({ x, y }: Point): Point {
    return { x: (x - this.x) / this.s, y: (y - this.y) / this.s };
  }
  /** Account for a span's changed world coordinates without moving it onscreen. */
  rebase(previous: Plane) {
    const center = this.toWorld({
      x: this.frameBox.x + this.frameBox.w / 2,
      y: 0,
    }).x;
    let offset = 0;
    let nearest = Infinity;
    const current = new Map(this.plane.spans.map((span) => [span.id, span]));
    for (const span of previous.spans) {
      const placed = current.get(span.id);
      if (!placed) continue;
      const at = span.x + span.w / 2;
      const distance = Math.abs(at - center);
      if (distance >= nearest) continue;
      nearest = distance;
      offset = at - (placed.x + placed.w / 2);
    }
    if (!offset) return;
    const dx = offset * this.s;
    this.x += dx;
    if (this.drag) this.drag.from.x += dx;
    if (this.motion?.kind === "spring") this.motion.q.x -= offset;
    this.apply();
  }

  apply() {
    this.world.style.transform = `translate3d(${String(this.x)}px, ${String(this.y)}px, 0) scale(${String(this.s)})`;
    this.hooks.onFrame(this);
  }

  private limits(s = this.s) {
    const { box } = this.plane;
    const free = this.frameBox;
    const axis = (start: number, size: number, low: number, room: number) => {
      const scaled = size * s;
      if (scaled <= room) {
        const middle = Math.round(low + (room - scaled) / 2 - start * s);
        return [middle, middle] as const;
      }
      return [
        Math.round(low + room - (start + size) * s),
        Math.round(low - start * s),
      ] as const;
    };
    const x = axis(box.x, box.w, free.x, free.w);
    const open = this.opening(this.level)?.x ?? Infinity;
    return {
      // Opening on whole spans may leave room after the last one.
      x: [Math.min(x[0], Math.round(open)) - this.slack, x[1]] as const,
      y: axis(box.y, box.h, free.y, free.h),
    };
  }
  private clamped(x: number, y: number, s = this.s): Point {
    const limits = this.limits(s);
    return { x: clamp(x, ...limits.x), y: clamp(y, ...limits.y) };
  }
  /** True when the world is taller than the view at this level. */
  get tall() {
    const [low, high] = this.limits().y;
    return low !== high;
  }

  homePlace(level = this.level, home = this.home): Point & { s: number } {
    const plane = this.planes[level] ?? this.plane;
    const s = this.base(level);
    const span = plane.spans.find(({ id }) => id === home.span) ??
      plane.spans.at(-1) ?? { id: "", x: plane.box.x, w: plane.box.w };
    const free = this.frameBox;
    const was = this.level;
    this.level = level;
    const edge = plane.spans.find(({ id }) => id === home.flush);
    const opening = home === this.home ? this.opening(level) : null;
    const x = opening
      ? opening.x
      : edge && (edge.x + edge.w - span.x) * s <= free.w
        ? free.x + free.w - (edge.x + edge.w) * s
        : free.x + free.w * home.at - (span.x + span.w / 2) * s;
    const at = this.clamped(x, free.y - plane.box.y * s, s);
    this.level = was;
    return { ...whole(at), s };
  }
  goHome(openSpan = false) {
    this.stop();
    const open = openSpan ? this.home.open : undefined;
    Object.assign(
      this,
      open
        ? this.homePlace(this.level, { span: open, at: 0.5 })
        : this.homePlace(),
    );
    this.apply();
  }
  resize(w: number, h: number) {
    const middle = this.toWorld({ x: this.view.w / 2, y: this.view.h / 2 });
    const first = !this.view.w;
    this.view = { w, h };
    if (first || !this.touched) {
      this.goHome(true);
      return;
    }
    this.s = this.base();
    Object.assign(
      this,
      whole(this.clamped(w / 2 - middle.x * this.s, h / 2 - middle.y * this.s)),
    );
    this.apply();
  }

  stop() {
    clearTimeout(this.idle);
    this.crossfade?.cancel();
    this.crossfade = undefined;
    this.motion = null;
    cancelAnimationFrame(this.frame);
    this.frame = 0;
  }
  private interruptCrossfade() {
    const animation = this.crossfade;
    if (!animation) return false;
    this.crossfade = undefined;
    if (animation.playState === "finished" || animation.playState === "idle")
      return false;
    const visible = new DOMMatrixReadOnly(
      getComputedStyle(this.world).transform,
    );
    animation.cancel();
    Object.assign(this, { x: visible.e, y: visible.f, s: visible.a });
    this.apply();
    return true;
  }
  private catchScale() {
    return (
      this.interruptCrossfade() ||
      (this.motion?.kind === "spring" && this.motion.settleScale === true)
    );
  }
  private rest() {
    this.stop();
    Object.assign(this, whole(this));
    this.apply();
  }
  private run(motion: Motion) {
    this.motion = motion;
    this.last = performance.now();
    this.motionStarted = this.last;
    cancelAnimationFrame(this.frame);
    this.frame = requestAnimationFrame(this.tick);
  }
  private finishSpring(motion: Extract<Motion, { kind: "spring" }>) {
    this.s = Math.exp(motion.s.target);
    this.x = motion.x.target - motion.q.x * this.s;
    this.y = motion.y.target - motion.q.y * this.s;
    this.apply();
    this.stop();
    motion.done?.();
  }
  private reduceMotion = () => {
    if (!this.reduced) return;
    const motion = this.motion;
    if (motion?.kind === "spring") this.finishSpring(motion);
    else if (motion?.kind === "coast") {
      Object.assign(this, this.clamped(this.x, this.y));
      this.rest();
    } else {
      this.crossfade?.cancel();
      this.crossfade = undefined;
    }
  };
  private tick = (now: number) => {
    const dt = clamp((now - this.last) / 1000, 0.001, 0.05);
    this.last = now;
    const motion = this.motion;
    if (!motion) return;
    if (this.reduced) {
      this.reduceMotion();
      return;
    }
    if (motion.kind === "coast") {
      const e = Math.exp(-dt / coastSeconds);
      this.x += motion.vx * coastSeconds * (1 - e);
      this.y += motion.vy * coastSeconds * (1 - e);
      motion.vx *= e;
      motion.vy *= e;
      const inside = this.clamped(this.x, this.y);
      const outX = inside.x !== this.x;
      const outY = inside.y !== this.y;
      this.apply();
      if (outX || outY) {
        this.flyBy(
          inside,
          outX ? motion.vx : 0,
          outY ? motion.vy : 0,
          settleResponse,
        );
        return;
      }
      if (Math.hypot(motion.vx, motion.vy) < 8) {
        this.rest();
        return;
      }
    } else {
      motion.x.step(dt);
      motion.y.step(dt);
      motion.s.step(dt);
      this.s = Math.exp(motion.s.value);
      this.x = motion.x.value - motion.q.x * this.s;
      this.y = motion.y.value - motion.q.y * this.s;
      const sStill = Math.abs(motion.s.value - motion.s.target) < 0.0008;
      if (
        (motion.x.still && motion.y.still && sStill) ||
        now - this.motionStarted >= 300
      ) {
        this.finishSpring(motion);
        return;
      }
      this.apply();
    }
    this.frame = requestAnimationFrame(this.tick);
  };

  /** Springs the camera to an offset, keeping the middle of the view as its anchor. */
  private flyBy(
    goal: Point & { s?: number; settleScale?: boolean },
    vx = 0,
    vy = 0,
    response = flyResponse,
    done?: () => void,
  ) {
    const s = goal.s ?? this.s;
    this.interruptCrossfade();
    const to = whole(goal);
    const free = this.frameBox;
    const mid = { x: free.x + free.w / 2, y: free.y + free.h / 2 };
    const q = { x: (mid.x - to.x) / s, y: (mid.y - to.y) / s };
    if (this.reduced) {
      Object.assign(this, { x: to.x, y: to.y, s });
      this.apply();
      this.stop();
      done?.();
      return;
    }
    const x = new Spring(q.x * this.s + this.x, mid.x, response);
    const y = new Spring(q.y * this.s + this.y, mid.y, response);
    x.velocity = vx;
    y.velocity = vy;
    this.run({
      kind: "spring",
      q,
      x,
      y,
      s: new Spring(Math.log(this.s), Math.log(s), response),
      settleScale: goal.settleScale,
      done,
    });
  }
  fly(to: Point & { s?: number }, done?: () => void) {
    this.touched = true;
    this.flyBy(to, 0, 0, flyResponse, done);
  }
  restorePlace(place: Point & { s: number }) {
    this.stop();
    this.touched = true;
    this.s = place.s;
    Object.assign(this, this.clamped(place.x, place.y));
    this.apply();
  }
  /** Focus a span in 240 ms. Input can interrupt at the current position. */
  stepToSpan(id: string, at = 0.42) {
    this.interruptCrossfade();
    this.stop();
    this.touched = true;
    const target = this.homePlace(
      this.level,
      id === this.home.span ? this.home : { span: id, at },
    );
    if (this.reduced || document.visibilityState !== "visible") {
      Object.assign(this, target);
      this.apply();
      return;
    }
    const from = { x: this.x, y: this.y, s: this.s };
    const start = performance.now();
    const step = (now: number) => {
      // A motion preference change interrupts an already-running step.
      const progress = this.reduced ? 1 : Math.min(1, (now - start) / 240);
      const eased = 1 - (1 - progress) ** 3;
      this.x = from.x + (target.x - from.x) * eased;
      this.y = from.y + (target.y - from.y) * eased;
      this.s = from.s + (target.s - from.s) * eased;
      this.apply();
      this.frame = progress < 1 ? requestAnimationFrame(step) : 0;
    };
    this.frame = requestAnimationFrame(step);
  }

  /** Back to the live edge. */
  now() {
    this.flyBy(this.homePlace());
  }
  toSpan(id: string, at = 0.5) {
    this.touched = true;
    this.flyBy(this.homePlace(this.level, { span: id, at }));
  }
  /** Stands a span at the left edge, with room after it. */
  toStart(id: string) {
    const span = this.plane.spans.find((each) => each.id === id);
    if (!span) return;
    this.touched = true;
    const goal = Math.round(-span.x * this.s);
    this.slack = 0;
    this.slack = Math.max(0, this.limits().x[0] - goal);
    this.flyBy({ x: goal, y: this.y });
  }
  /** Moves as little as it can until a place in the view is clear of what floats over it. */
  reveal(rect: DOMRect, pad = 24) {
    const stage = this.stage.getBoundingClientRect();
    this.revealLocal(
      {
        x: rect.left - stage.left,
        y: rect.top - stage.top,
        w: rect.width,
        h: rect.height,
      },
      pad,
      false,
    );
  }

  revealHorizontal(x: number, width: number, pad: number) {
    this.revealLocal(
      { x: x * this.s + this.x, y: 0, w: width * this.s, h: 0 },
      pad,
      true,
    );
  }

  private revealLocal(rect: Box, pad: number, horizontalOnly: boolean) {
    const free = this.frameBox;
    // Measured from where the view is going, so a move under way is not cut short.
    const goal =
      this.motion?.kind === "spring"
        ? {
            x: this.motion.x.target - this.motion.q.x * this.s,
            y: this.motion.y.target - this.motion.q.y * this.s,
          }
        : { x: this.x, y: this.y };
    const left = rect.x - pad + goal.x - this.x;
    const top = rect.y - pad + goal.y - this.y;
    const right = left + rect.w + pad * 2;
    const bottom = top + rect.h + pad * 2;
    let dx = 0;
    let dy = 0;
    if (right > free.x + free.w) dx = free.x + free.w - right;
    if (left + dx < free.x) dx = free.x - left;
    if (!horizontalOnly) {
      if (bottom > free.y + free.h) dy = free.y + free.h - bottom;
      if (top + dy < free.y) dy = free.y - top;
    }
    if (!dx && !dy) return;
    this.touched = true;
    this.flyBy({ x: goal.x + dx, y: goal.y + dy });
  }
  glideBy(dx: number, dy: number) {
    const crossing = this.catchScale();
    const s = crossing ? this.base() : this.s;
    this.touched = true;
    const from =
      this.motion?.kind === "spring"
        ? {
            x: this.motion.x.target - this.motion.q.x * s,
            y: this.motion.y.target - this.motion.q.y * s,
          }
        : crossing
          ? this.settledAt(this.center)
          : this;
    this.flyBy(
      {
        ...this.clamped(from.x + dx, from.y + dy, s),
        s,
        settleScale: crossing,
      },
      0,
      0,
      0.26,
    );
  }

  private aim(level: number, point: Point, relative: number, settle: boolean) {
    const from = this.plane;
    const world = this.toWorld(point);
    const span = from.spans.find(({ x, w }) => world.x < x + w) ??
      from.spans.at(-1) ?? { id: "", x: from.box.x, w: from.box.w };
    this.zoomChange = {
      level,
      fit: false,
      point,
      span: span.id,
      fraction: (world.x - span.x) / span.w,
      y: world.y,
      relative,
      settle,
    };
  }

  private fadeLevel(expanding: boolean, anchor?: Point) {
    if (this.reduced) return;
    const scale = expanding ? 0.985 : 1.015;
    const x = anchor ? anchor.x + (this.x - anchor.x) * scale : this.x;
    const y = anchor ? anchor.y + (this.y - anchor.y) * scale : this.y;
    this.crossfade = this.world.animate(
      [
        {
          opacity: 0,
          transform: `translate3d(${String(x)}px, ${String(y)}px, 0) scale(${String(this.s * scale)})`,
        },
        { opacity: 1, transform: this.world.style.transform },
      ],
      { duration: 220, easing: "ease-out" },
    );
  }

  /** Apply a planned transition only after its controlled plane is rendered. */
  commitLevel(level: number) {
    const change = this.zoomChange;
    this.zoomChange = undefined;
    const fromOverview = this.level === 0;
    this.level = level;
    if (!change || change.level !== level) {
      this.goHome();
      return;
    }
    if (change.fit) {
      this.goHome();
      this.fadeLevel(false);
      return;
    }

    const to = this.plane;
    const next = to.spans.find(({ id }) => id === change.span) ??
      to.spans.at(-1) ?? { id: "", x: to.box.x, w: to.box.w };
    this.s = this.base() * change.relative;
    this.x = change.point.x - (next.x + change.fraction * next.w) * this.s;
    this.y = change.point.y - change.y * this.s;
    if (fromOverview) {
      if (change.settle) {
        const target = this.settledAt(change.point);
        Object.assign(this, whole(target), { s: target.s });
      }
      this.apply();
      this.fadeLevel(true, change.point);
    } else if (change.settle) this.settle(change.point);
    else this.apply();
  }

  private zoomTo(level: number, at: Point, relative: number, settle: boolean) {
    this.interruptCrossfade();
    this.stop();
    if (level === 0 || this.level === 0) this.slack = 0;
    if (level === 0) {
      this.zoomChange = { level, fit: true };
    } else this.aim(level, at, this.level === 0 ? 1 : relative, settle);
    this.hooks.onLevel(level);
  }

  zoomBy(p: Point, factor: number) {
    this.touched = true;
    this.interruptCrossfade();
    this.stop();
    const pending = this.zoomChange;
    if (pending) {
      if (!pending.fit)
        this.aim(
          pending.level,
          p,
          clamp(pending.relative * factor, 0.8 / stretch, 1.2 * stretch),
          pending.settle,
        );
      return;
    }
    const q = this.toWorld(p);
    const rel = (this.s / this.base()) * factor;
    if (
      (this.level === 0 && rel > stretch) ||
      (this.level === 1 && rel < 1 / stretch)
    ) {
      this.zoomTo(this.level === 0 ? 1 : 0, p, 1, false);
      return;
    }
    if (rel > stretch && this.level < this.planes.length - 1) {
      this.zoomTo(this.level + 1, p, rel / stretch / stretch, false);
      return;
    }
    if (rel < 1 / stretch && this.level > 0) {
      this.zoomTo(this.level - 1, p, rel * stretch * stretch, false);
      return;
    }
    this.s = this.base() * clamp(rel, 0.8 / stretch, 1.2 * stretch);
    this.x = p.x - q.x * this.s;
    this.y = p.y - q.y * this.s;
    this.apply();
  }
  private settledAt(p: Point) {
    const s = this.base();
    const q = this.toWorld(p);
    return { ...this.clamped(p.x - q.x * s, p.y - q.y * s, s), s };
  }

  /** Springs to the level's own size, keeping the point under the pointer. */
  settle(p: Point) {
    if (this.zoomChange) {
      if (!this.zoomChange.fit) this.zoomChange.settle = true;
      return;
    }
    const target = this.settledAt(p);
    if (
      this.crossfade &&
      this.s === target.s &&
      Math.abs(this.x - target.x) < 0.5 &&
      Math.abs(this.y - target.y) < 0.5
    )
      return;
    this.flyBy(
      this.interruptCrossfade() ? this.settledAt(p) : target,
      0,
      0,
      settleResponse,
    );
  }
  toLevel(level: number, p?: Point) {
    if (level === this.level && !this.zoomChange) {
      this.settle(this.center);
      return;
    }
    if (level === this.zoomChange?.level) return;
    this.touched = true;
    if (level === this.level) {
      this.zoomChange = undefined;
      this.hooks.onLevel(level);
      this.settle(p ?? this.center);
      return;
    }
    this.zoomTo(
      level,
      p ?? this.center,
      level > this.level ? 1 / stretch : stretch,
      true,
    );
  }

  get targetLevel() {
    return this.zoomChange?.level ?? this.level;
  }
  get center(): Point {
    const free = this.frameBox;
    return { x: free.x + free.w / 2, y: free.y + free.h / 2 };
  }

  private local(event: { clientX: number; clientY: number }): Point {
    const box = this.stage.getBoundingClientRect();
    return { x: event.clientX - box.left, y: event.clientY - box.top };
  }
  down = (event: PointerEvent) => {
    if (
      event.button !== 0 ||
      (event.target as Element).closest("[data-hud], input, textarea")
    )
      return;
    if (!this.pointers.size) this.suppressClick = false;
    const p = this.local(event);
    this.pointers.set(event.pointerId, p);
    if (this.pointers.size === 2) {
      this.startPinch();
      return;
    }
    const settleScale = this.catchScale();
    const caught = this.motion !== null && !settleScale;
    this.stop();
    this.drag = {
      at: p,
      from: { x: this.x, y: this.y },
      moved: false,
      caught,
      settleScale,
      samples: [{ t: event.timeStamp, p }],
    };
  };
  private startPinch() {
    const [a, b] = [...this.pointers.values()] as [Point, Point];
    this.interruptCrossfade();
    this.stop();
    for (const id of this.pointers.keys()) this.stage.setPointerCapture(id);
    this.drag = null;
    this.suppressClick = true;
    this.pinch = {
      gap: Math.hypot(a.x - b.x, a.y - b.y),
      mid: { x: (a.x + b.x) / 2, y: (a.y + b.y) / 2 },
    };
  }
  move = (event: PointerEvent) => {
    if (!this.pointers.has(event.pointerId)) return;
    const p = this.local(event);
    this.pointers.set(event.pointerId, p);
    if (this.pinch && this.pointers.size === 2) {
      const [a, b] = [...this.pointers.values()] as [Point, Point];
      const gap = Math.hypot(a.x - b.x, a.y - b.y);
      const mid = { x: (a.x + b.x) / 2, y: (a.y + b.y) / 2 };
      this.interruptCrossfade();
      this.x += mid.x - this.pinch.mid.x;
      this.y += mid.y - this.pinch.mid.y;
      this.zoomBy(mid, gap / this.pinch.gap);
      this.pinch = { gap, mid };
      return;
    }
    const drag = this.drag;
    if (!drag) return;
    const dx = p.x - drag.at.x;
    const dy = p.y - drag.at.y;
    if (!drag.moved) {
      if (Math.hypot(dx, dy) < (event.pointerType === "touch" ? 10 : 5)) return;
      drag.moved = true;
      // Starts from here, so the world doesn't jump by the slack.
      drag.at = p;
      drag.from = { x: this.x, y: this.y };
      this.touched = true;
      this.stage.setPointerCapture(event.pointerId);
      this.stage.dataset.dragging = "";
    }
    drag.samples.push({ t: event.timeStamp, p });
    while (
      drag.samples.length > 2 &&
      event.timeStamp - (drag.samples[0]?.t ?? event.timeStamp) > 90
    )
      drag.samples.shift();
    const limits = this.limits();
    const pull = (
      value: number,
      [low, high]: readonly [number, number],
      size: number,
    ) =>
      value < low
        ? low + soft(value - low, size)
        : value > high
          ? high + soft(value - high, size)
          : value;
    this.x = pull(drag.from.x + p.x - drag.at.x, limits.x, this.view.w);
    this.y = pull(drag.from.y + p.y - drag.at.y, limits.y, this.view.h);
    this.apply();
  };
  up = (event: PointerEvent) => {
    if (!this.pointers.delete(event.pointerId)) return;
    if (this.pinch) {
      const { mid } = this.pinch;
      this.pinch = null;
      delete this.stage.dataset.dragging;
      this.settle(mid);
      return;
    }
    const drag = this.drag;
    this.drag = null;
    delete this.stage.dataset.dragging;
    if (!drag) return;
    if (drag.moved || drag.caught) this.suppressClick = true;
    if (!drag.moved && !drag.settleScale) return;
    const first = drag.samples[0];
    const last = drag.samples.at(-1);
    if (!first || !last) return;
    const time = Math.max(1, last.t - first.t) / 1000;
    const still = event.timeStamp - last.t > 60;
    const vx = still ? 0 : (last.p.x - first.p.x) / time;
    const vy = still ? 0 : (last.p.y - first.p.y) / time;
    if (drag.settleScale) {
      this.flyBy(
        { ...this.settledAt(last.p), settleScale: true },
        vx,
        this.tall ? vy : 0,
        settleResponse,
      );
      return;
    }
    const inside = this.clamped(this.x, this.y);
    if (inside.x !== this.x || (inside.y !== this.y && this.tall)) {
      this.flyBy(inside, vx, 0, settleResponse);
      return;
    }
    if (inside.y !== this.y) {
      if (Math.abs(vx) < 60 || this.reduced) {
        this.flyBy(inside, 0, 0, settleResponse);
        return;
      }
      const to = this.clamped(this.x + vx * coastSeconds, inside.y);
      this.flyBy(to, vx, 0, 0.6);
      return;
    }
    if (this.reduced || Math.hypot(vx, vy) < 60) {
      this.rest();
      return;
    }
    this.run({ kind: "coast", vx, vy: this.tall ? vy : 0 });
  };
  private click = (event: MouseEvent) => {
    if (!this.suppressClick || event.detail === 0) return;
    this.suppressClick = false;
    event.stopPropagation();
    event.preventDefault();
  };
  wheel = (event: WheelEvent) => {
    if ((event.target as Element).closest("[data-hud]")) return;
    event.preventDefault();
    if (event.ctrlKey || event.metaKey) {
      const p = this.local(event);
      this.zoomBy(p, Math.exp(-clamp(event.deltaY, -36, 36) * 0.011));
      clearTimeout(this.idle);
      this.idle = window.setTimeout(() => {
        this.settle(p);
      }, 150);
      return;
    }
    const unit = event.deltaMode === 1 ? 18 : 1;
    let dx = event.deltaX * unit;
    let dy = event.deltaY * unit;
    if (event.shiftKey && !dx) [dx, dy] = [dy, 0];
    if (!this.tall && Math.abs(dy) > Math.abs(dx)) [dx, dy] = [dy, 0];
    // A notched wheel sends whole steps, so those glide; a trackpad tracks the fingers.
    if (Math.abs(dx) >= 80 || Math.abs(dy) >= 80) {
      this.glideBy(-dx, -dy);
      return;
    }
    const crossing = this.catchScale();
    this.stop();
    this.touched = true;
    if (crossing) Object.assign(this, this.settledAt(this.local(event)));
    Object.assign(this, this.clamped(this.x - dx, this.y - dy));
    this.apply();
    clearTimeout(this.idle);
    this.idle = window.setTimeout(() => {
      if (!this.motion && !this.drag) this.rest();
    }, 120);
  };
  key = (event: KeyboardEvent) => {
    if (
      (event.target as Element).closest(
        "input, textarea, [role=menu], [data-hud]",
      )
    )
      return;
    if (!this.shortcuts && ["+", "=", "-"].includes(event.key)) return;
    const step = event.shiftKey ? 420 : 160;
    const move = (dx: number, dy: number) => {
      const crossing = this.catchScale();
      this.stop();
      this.touched = true;
      if (crossing) Object.assign(this, this.settledAt(this.center));
      Object.assign(this, this.clamped(this.x + dx, this.y + dy));
      this.apply();
    };
    const keys: Record<string, () => void> = {
      ArrowLeft: () => {
        move(step, 0);
      },
      ArrowRight: () => {
        move(-step, 0);
      },
      ArrowUp: () => {
        move(0, step);
      },
      ArrowDown: () => {
        move(0, -step);
      },
      "+": () => {
        this.toLevel(Math.min(this.targetLevel + 1, this.planes.length - 1));
      },
      "=": () => {
        this.toLevel(Math.min(this.targetLevel + 1, this.planes.length - 1));
      },
      "-": () => {
        this.toLevel(Math.max(this.targetLevel - 1, 0));
      },
      Home: () => {
        const first =
          getComputedStyle(this.stage).direction === "rtl"
            ? this.plane.spans.at(-1)
            : this.plane.spans[0];
        this.stop();
        this.touched = true;
        Object.assign(
          this,
          this.homePlace(this.level, { span: first?.id ?? "", at: 0.5 }),
        );
        this.apply();
      },
      End: () => {
        this.touched = true;
        this.hooks.onNow();
        this.goHome();
      },
    };
    const act =
      event.metaKey || event.ctrlKey || event.altKey
        ? undefined
        : keys[event.key];
    if (!act) return;
    event.preventDefault();
    clearTimeout(this.idle);
    act();
  };
  listen() {
    const { stage } = this;
    this.motionPreference.addEventListener("change", this.reduceMotion);
    const preference = new MutationObserver(this.reduceMotion);
    preference.observe(document.documentElement, {
      attributes: true,
      attributeFilter: ["data-motion"],
    });
    stage.addEventListener("pointerdown", this.down);
    stage.addEventListener("pointermove", this.move);
    stage.addEventListener("pointerup", this.up);
    stage.addEventListener("pointercancel", this.up);
    stage.addEventListener("click", this.click, true);
    stage.addEventListener("wheel", this.wheel, { passive: false });
    stage.addEventListener("keydown", this.key);
    return () => {
      this.stop();
      clearTimeout(this.idle);
      this.motionPreference.removeEventListener("change", this.reduceMotion);
      preference.disconnect();
      stage.removeEventListener("pointerdown", this.down);
      stage.removeEventListener("pointermove", this.move);
      stage.removeEventListener("pointerup", this.up);
      stage.removeEventListener("pointercancel", this.up);
      stage.removeEventListener("click", this.click, true);
      stage.removeEventListener("wheel", this.wheel);
      stage.removeEventListener("keydown", this.key);
    };
  }
}
