import { useTranslations } from "#translator";
import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import { partClassName } from "../../styles/part-class-name";
import { TableScroll } from "./table-scroll";
import styles from "./table.module.css";
export type TableProps = PartProps<"table"> & {
  variant?: "framed" | "stacked";
};
export function Table({
  variant = "stacked",
  render,
  className,
  ...props
}: TableProps) {
  const t = useTranslations();
  return (
    <TableScroll
      label={props["aria-label"] ?? t("ui.primitives.table.label")}
      variant={variant}
    >
      {renderElement(
        "table",
        mergeProps(
          {
            className: partClassName(styles.table, className),
            "data-variant": variant,
          },
          props,
        ),
        render,
      )}
    </TableScroll>
  );
}

export type TableHeaderProps = PartProps<"thead">;
export function TableHeader({ render, className, ...props }: TableHeaderProps) {
  return renderElement(
    "thead",
    mergeProps({ className: partClassName(styles.header, className) }, props),
    render,
  );
}
export type TableBodyProps = PartProps<"tbody">;
export function TableBody({ render, className, ...props }: TableBodyProps) {
  return renderElement(
    "tbody",
    mergeProps({ className: partClassName(styles.body, className) }, props),
    render,
  );
}
export type TableHeadProps = Omit<PartProps<"th">, "align"> & {
  align?: PartProps<"th">["align"] | "start" | "end";
  hideWhenNarrow?: boolean;
};
export function TableHead({
  align,
  hideWhenNarrow,
  render,
  className,
  ...props
}: TableHeadProps) {
  return renderElement(
    "th",
    mergeProps(
      {
        className: partClassName(styles.head, className),
        scope: "col",
        "data-align": align,
        "data-hide-narrow": hideWhenNarrow ? "" : undefined,
        align: align === "start" || align === "end" ? undefined : align,
      },
      props,
    ),
    render,
  );
}
export type TableCellProps = Omit<PartProps<"td">, "align"> & {
  align?: PartProps<"td">["align"] | "start" | "end";
  hideWhenNarrow?: boolean;
};
export function TableCell({
  align,
  hideWhenNarrow,
  render,
  className,
  ...props
}: TableCellProps) {
  return renderElement(
    "td",
    mergeProps(
      {
        className: partClassName(styles.cell, className),
        "data-align": align,
        "data-hide-narrow": hideWhenNarrow ? "" : undefined,
        align: align === "start" || align === "end" ? undefined : align,
      },
      props,
    ),
    render,
  );
}
export type TableRowProps = PartProps<"tr"> & { selected?: boolean };
export function TableRow({
  selected = false,
  render,
  className,
  ...props
}: TableRowProps) {
  return renderElement(
    "tr",
    mergeProps(
      {
        className: partClassName(styles.row, className),
        "data-selected": selected ? "" : undefined,
        "aria-selected": selected || undefined,
      },
      props,
    ),
    render,
  );
}
