"use client";

import type { Meta, StoryObj } from "@storybook/react-vite";
import { useState } from "react";
import { nativeFocusOriginProps } from "./focus-origin";
import { cx } from "./cx";
import { TokenPage, TokenValue } from "./token-page";
import styles from "./token-pages.module.css";

const durations = [
  { name: "fast", use: "Press and toggles", progress: false },
  { name: "base", use: "Menus, popovers and tooltips", progress: false },
  {
    name: "slow",
    use: "Dialogs, panels and view transitions",
    progress: false,
  },
  { name: "tooltip-delay", use: "Wait before a tooltip shows", progress: true },
  {
    name: "loading-delay",
    use: "Wait before a still loading skeleton shows",
    progress: true,
  },
  { name: "toast", use: "How long a toast stays", progress: true },
  { name: "spin", use: "One turn of a progress indicator", progress: true },
  { name: "reveal", use: "Marketing section entrance", progress: true },
  { name: "scene", use: "Longest marketing scene step", progress: true },
  {
    name: "scene-total",
    use: "Longest complete marketing scene",
    progress: true,
  },
  {
    name: "loop",
    use: "Shortest marketing illustration cycle",
    progress: true,
  },
];
const easings = [
  { name: "out", use: "Things appearing and leaving" },
  { name: "in-out", use: "Things moving across the screen" },
  { name: "linear", use: "A progress indicator’s turn" },
];
const geometry = [
  "offset-dialog",
  "offset-toast",
  "offset-reveal",
  "scale-menu",
  "scale-press",
];

function MotionPage() {
  const [replay, setReplay] = useState(0);
  return (
    <TokenPage title="Motion">
      <p>
        Replay each duration and easing. Timing values above the product motion
        limit use a single progress turn to show their length; delays and
        lifetimes are not movement durations.
      </p>
      <button
        {...nativeFocusOriginProps}
        className={styles.replay}
        type="button"
        onClick={() => {
          setReplay((value) => value + 1);
        }}
      >
        Replay motion samples
      </button>
      <div
        className={cx(styles.grid, replay > 0 && styles.playing)}
        key={replay}
      >
        {durations.map(({ name, use, progress }) => (
          <section className={styles.sample} key={name}>
            <h2 className={styles.name}>--duration-{name}</h2>
            <p>{use}</p>
            <TokenValue property={`--duration-${name}`} />
            <div className={styles.motionTrack} aria-hidden="true">
              <div
                className={cx(styles.motionBox, progress && styles.progress)}
                style={{
                  animationDuration: `var(--duration-${name})`,
                  animationTimingFunction: `var(--easing-${progress ? "linear" : "out"})`,
                }}
              />
            </div>
          </section>
        ))}
        {easings.map(({ name, use }) => (
          <section className={styles.sample} key={name}>
            <h2 className={styles.name}>--easing-{name}</h2>
            <p>{use}</p>
            <TokenValue property={`--easing-${name}`} />
            <div className={styles.motionTrack} aria-hidden="true">
              <div
                className={cx(
                  styles.motionBox,
                  name === "linear" && styles.progress,
                )}
                style={{
                  animationDuration: `var(--duration-${name === "linear" ? "spin" : "slow"})`,
                  animationTimingFunction: `var(--easing-${name})`,
                }}
              />
            </div>
          </section>
        ))}
      </div>
      <h2 className={styles.sectionTitle}>Offsets, scales and stagger</h2>
      {geometry.map((name) => (
        <section className={styles.sample} key={name}>
          <h3 className={styles.name}>--{name}</h3>
          <TokenValue property={`--${name}`} />
          <div className={styles.motionTrack} aria-hidden="true">
            <div
              className={styles.motionBox}
              style={{
                transform: name.startsWith("scale-")
                  ? `scale(var(--${name}))`
                  : `translateX(var(--${name}))`,
              }}
            />
          </div>
        </section>
      ))}
      <section className={styles.sample}>
        <h3 className={styles.name}>--stagger-reveal</h3>
        <p>Delay between marketing items that reveal together.</p>
        <TokenValue property="--stagger-reveal" />
      </section>
      <h2 className={styles.sectionTitle}>Reduced motion</h2>
      <p>
        With the system preference or Motion toolbar set to reduce, offsets
        become 0px, scales become 1, and base and slow durations become fast
        (120ms). View transitions stop. These samples replay as fades capped at
        the live fast duration, with no movement or scaling.
      </p>
      <p>
        Marketing reveals show their content immediately, scenes show their last
        frame and loops stay still.
      </p>
    </TokenPage>
  );
}
const meta = {
  title: "Foundations/Motion",
  component: MotionPage,
  tags: ["autodocs"],
} satisfies Meta<typeof MotionPage>;
export default meta;
export const AllTokens: StoryObj<typeof meta> = {};
