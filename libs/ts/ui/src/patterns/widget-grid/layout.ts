import type { ReactNode, RefObject } from "react";
import type { ToastRegionProps } from "../../primitives/toast";
import type { WidgetFrameDesktopSize } from "../widget-frame";

export interface WidgetGridItem {
  key: string;
  id: string;
  size: WidgetFrameDesktopSize;
  scope?: readonly string[];
}

export type WidgetGridItemInput = Omit<WidgetGridItem, "key">;

export interface WidgetGridTemplate {
  id: string;
  name: string;
  items: readonly WidgetGridItemInput[];
}

export interface WidgetGridValue {
  items: readonly WidgetGridItem[];
  templateId?: string;
  /** Caller-owned version of the saved layout. */
  revision?: number | string;
}

export interface WidgetGridFeedback {
  toaster: NonNullable<ToastRegionProps["toaster"]>;
  renderToast?: ToastRegionProps["children"];
}

export interface WidgetGridGallery {
  value: WidgetGridValue;
  addedKeys?: readonly string[];
  add: (item: WidgetGridItemInput) => string | undefined;
  remove: (key: string) => void;
  applyTemplate: (id: string) => void;
  close: () => void;
}

export type PageWidget = {
  id: string;
  kind: string;
  size: WidgetGridItem["size"];
};

export type WidgetControls = {
  sizes: readonly WidgetGridItem["size"][];
  removable: boolean;
};

type LayoutChooser = {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  content: ReactNode;
};

export type WidgetPageEdit = {
  afterToolbar?: ReactNode;
  items: readonly PageWidget[];
  onItemsChange: (items: PageWidget[]) => void;
  onCancel: () => void;
  onSave: () => void;
  onReset?: () => void;
  /** A save is on its way: Save and Save mine show it, Cancel waits and the draft takes no change. */
  saving?: boolean;
  saveDisabled?: boolean;
  gallery?: LayoutChooser;
  templates?: LayoutChooser;
  conflict?: {
    title: string;
    onDismiss: () => void;
    onUseLatest: () => void;
    onSaveMine: () => void;
  };
};

export type WidgetPageProps = {
  header: (editAction: ReactNode) => ReactNode;
  before?: ReactNode;
  items: readonly PageWidget[];
  name: (kind: string) => string;
  renderWidget: (item: PageWidget, editing: boolean) => ReactNode;
  onEdit?: () => void;
  editTrigger?: RefObject<HTMLButtonElement | null>;
  edit?: WidgetPageEdit;
  phone?: boolean;
  variant: "configurable" | "reorder-only";
  controls?: (item: PageWidget) => WidgetControls | undefined;
};

export function templateChanges(
  items: readonly WidgetGridItem[],
  template: WidgetGridTemplate,
) {
  const remaining = items.map((item, index) => ({ item, index }));
  const order: number[] = [];
  let changes = 0;
  for (const target of template.items) {
    const match = remaining.findIndex(({ item }) => item.id === target.id);
    const [found] = match < 0 ? [] : remaining.splice(match, 1);
    if (!found) {
      changes++;
      continue;
    }
    const { item, index } = found;
    order.push(index);
    const targetScope = new Set(target.scope);
    const itemScope = new Set(item.scope);
    if (
      targetScope.size !== itemScope.size ||
      [...itemScope].some((id) => !targetScope.has(id))
    )
      changes++;
  }
  const lengths: number[] = [];
  for (const [position, index] of order.entries()) {
    const smaller = order
      .slice(0, position)
      .map((other, previous) => (other < index ? (lengths[previous] ?? 0) : 0));
    lengths.push(1 + Math.max(0, ...smaller));
  }
  return changes + remaining.length + order.length - Math.max(0, ...lengths);
}
