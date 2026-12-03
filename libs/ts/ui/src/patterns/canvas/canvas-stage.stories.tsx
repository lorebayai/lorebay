import type { Meta, StoryObj } from "@storybook/react-vite";
import { useState } from "react";
import { Button } from "../../primitives/button";
import { CanvasStage, useCanvasCamera, type Plane } from "./index";
import styles from "./canvas-stage-stories.module.css";

const makePlane = (width: number, height: number): Plane => ({
  box: { x: 0, y: 0, w: 3 * width, h: height },
  spans: ["A", "B", "C"].map((id, index) => ({
    id,
    x: index * width,
    w: width,
  })),
  fit: "height",
  min: 1,
  max: 2,
});

const planes = [makePlane(160, 200), makePlane(360, 200)];
const insets = { top: 16, right: 16, bottom: 16, left: 16 };
const home = { span: "C", at: 0.65 };

function CanvasExample() {
  const [level, setLevel] = useState(1);
  const { stage, world, camera } = useCanvasCamera({
    planes,
    level,
    onLevel: setLevel,
    insets,
    home,
    live: home.span,
  });
  const plane = planes[level] ?? planes[1];
  if (!plane) return null;
  return (
    <main className={styles.example}>
      <h1>Canvas stage</h1>
      <div className={styles.controls}>
        <Button
          size="lg"
          disabled={level === 0}
          onClick={() => {
            setLevel(0);
          }}
        >
          Zoom out
        </Button>
        <Button
          size="lg"
          disabled={level === 1}
          onClick={() => {
            setLevel(1);
          }}
        >
          Zoom in
        </Button>
        <Button
          size="lg"
          onClick={() => {
            camera.current?.goHome();
          }}
        >
          Return to C
        </Button>
      </div>
      <CanvasStage
        className={styles.stage}
        worldClassName={styles.world}
        stageRef={stage}
        worldRef={world}
        role="region"
        aria-label="Spans A, B and C"
      >
        {plane.spans.map(({ id, x, w }) => (
          <div
            key={id}
            className={styles.span}
            style={{
              insetInlineStart: x,
              inlineSize: w,
              blockSize: plane.box.h,
            }}
          >
            Span {id}
          </div>
        ))}
      </CanvasStage>
    </main>
  );
}

const meta = {
  title: "Patterns/CanvasStage",
  component: CanvasExample,
  parameters: { layout: "fullscreen" },
} satisfies Meta<typeof CanvasExample>;

export default meta;
type Story = StoryObj<typeof meta>;

export const PointerAndKeyboard: Story = {};
export const Touch: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
};
export const ReducedMotion: Story = { globals: { motion: "reduce" } };
