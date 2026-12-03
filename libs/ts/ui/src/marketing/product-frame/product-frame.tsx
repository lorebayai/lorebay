import { useId, type ComponentProps, type ReactNode } from "react";
import { cx } from "../../styles/cx";
import styles from "./product-frame.module.css";

// Drawing units mirror pixel tokens so the geometry scales with the frame.
const frameRadius = 10;
const blockRadius = 6;
const lineHeight = 8;
const lineRadius = 4;
const chipHeight = 24;
const chipRadius = 12;
const avatarRadius = 12;

export type ProductFrameProps = Omit<
  ComponentProps<"svg">,
  "children" | "viewBox" | "role" | "width" | "height"
> & {
  label: string;
  /** Drawing width in units. Render at least width × 6 / 7 px wide (343px by default) to keep 14-unit words at 12px. */
  width?: number;
  height?: number;
  children: ReactNode;
};

export function ProductFrame({
  label,
  width = 400,
  height = 250,
  className,
  children,
  ...svg
}: ProductFrameProps): React.JSX.Element {
  const clipId = useId();

  return (
    <svg
      {...svg}
      viewBox={`0 0 ${String(width)} ${String(height)}`}
      role="img"
      aria-label={label}
      focusable="false"
      className={cx(styles.frame, className)}
    >
      <defs>
        <clipPath id={clipId}>
          <rect width={width} height={height} rx={frameRadius} />
        </clipPath>
      </defs>
      <rect
        className={styles.background}
        width={width}
        height={height}
        rx={frameRadius}
      />
      <g clipPath={`url(#${clipId})`}>{children}</g>
    </svg>
  );
}

export type FrameLineProps = Omit<
  ComponentProps<"rect">,
  "x" | "y" | "width" | "height"
> & { x: number; y: number; width: number };

export function FrameLine({
  x,
  y,
  width,
  className,
  ...rect
}: FrameLineProps): React.JSX.Element {
  return (
    <rect
      x={x}
      y={y}
      width={width}
      height={lineHeight}
      rx={lineRadius}
      {...rect}
      className={cx(styles.line, className)}
    />
  );
}

export type FrameBlockProps = FrameLineProps & {
  height: number;
  tone?: "sunken" | "hover" | "raised" | "primary-subtle";
};

export function FrameBlock({
  x,
  y,
  width,
  height,
  tone = "sunken",
  className,
  ...rect
}: FrameBlockProps): React.JSX.Element {
  return (
    <rect
      x={x}
      y={y}
      width={width}
      height={height}
      rx={blockRadius}
      {...rect}
      className={cx(styles.block, className)}
      data-tone={tone}
    />
  );
}

export type FrameAvatarProps = Omit<
  ComponentProps<"circle">,
  "cx" | "cy" | "r"
> & { cx: number; cy: number };

export function FrameAvatar({
  cx: centerX,
  cy,
  className,
  ...circle
}: FrameAvatarProps): React.JSX.Element {
  return (
    <circle
      {...circle}
      cx={centerX}
      cy={cy}
      r={avatarRadius}
      className={cx(styles.avatar, className)}
    />
  );
}

export type FrameChipProps = Omit<ComponentProps<"g">, "children"> & {
  x: number;
  y: number;
  width: number;
  tone?: "neutral" | "primary" | "success" | "warning";
  children?: string;
};

export function FrameChip({
  x,
  y,
  width,
  tone = "neutral",
  children,
  className,
  ...group
}: FrameChipProps): React.JSX.Element {
  return (
    <g {...group} className={cx(styles.chip, className)} data-tone={tone}>
      <rect x={x} y={y} width={width} height={chipHeight} rx={chipRadius} />
      {children && (
        <text
          className={styles.chipLabel}
          x={x + width / 2}
          y={y + chipHeight / 2}
          textAnchor="middle"
          dominantBaseline="central"
        >
          {children}
        </text>
      )}
    </g>
  );
}

export type FrameTextProps = Omit<
  ComponentProps<"text">,
  "x" | "y" | "children"
> & { x: number; y: number; children: string };

export function FrameText({
  x,
  y,
  children,
  className,
  ...text
}: FrameTextProps): React.JSX.Element {
  return (
    <text {...text} x={x} y={y} className={cx(styles.text, className)}>
      {children}
    </text>
  );
}
