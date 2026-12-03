import { useMemo, type CSSProperties } from "react";
import type { GoalRoadCanvasProps } from "./goal-road-canvas";
import type { Chapter } from "./records";
import type { placeGoalRoad } from "./layout";

export function DetailRoad({
  placement,
  chapter,
  visible,
  rtl,
  usable,
  render,
}: {
  placement: ReturnType<typeof placeGoalRoad>;
  chapter?: Chapter;
  visible: { left: number; right: number };
  rtl: boolean;
  usable: number;
  render: GoalRoadCanvasProps["renderDetail"];
}) {
  const { sheetX, sheetWidth, sheetAbove, sheetEdge, sheetRoom } = placement;
  const left = rtl ? usable - sheetX - sheetWidth : sheetX;
  const style = useMemo(
    () =>
      ({
        "--sheet-x": String(sheetX) + "px",
        "--sheet-start": sheetAbove ? "auto" : String(sheetEdge) + "px",
        "--sheet-end": sheetAbove ? String(sheetEdge) + "px" : "auto",
        "--sheet-width": String(sheetWidth) + "px",
        "--sheet-height": String(sheetRoom) + "px",
      }) as CSSProperties,
    [sheetAbove, sheetEdge, sheetRoom, sheetWidth, sheetX],
  );
  if (!chapter || left + sheetWidth < visible.left || left > visible.right)
    return null;
  return render(chapter, sheetRoom, style);
}
