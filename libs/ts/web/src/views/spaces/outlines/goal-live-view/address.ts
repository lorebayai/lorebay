export type Open =
  | {
      kind:
        "chapter" | "task" | "check" | "step" | "notes" | "record" | "request";
      id: string;
    }
  | { kind: "checks" | "plan" | "history" | "stop" | "work" };

export type LiveViewAddress = {
  zoom: number;
  chapterId?: string;
  open?: Open;
  version?: number;
  view?: "grid";
};
