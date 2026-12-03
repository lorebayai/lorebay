import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import { Seal } from "../../brand/seal";
import { Delayed } from "../../primitives/delayed";
import { Spinner } from "../../primitives/spinner";
import { partClassName } from "../../styles/part-class-name";
import styles from "./page-loading.module.css";

export type PageLoadingProps = Omit<PartProps<"div">, "children"> & {
  label: string;
};

export function PageLoading({
  label,
  render,
  className,
  ...props
}: PageLoadingProps) {
  const own = {
    className: partClassName(styles.loading, className),
    role: "status",
    children: (
      <Delayed className={styles.content}>
        <Seal pose="loading" size="moment" className={styles.picture} />
        <Spinner className={styles.spinner} />
        <p className={styles.caption}>{label}</p>
      </Delayed>
    ),
  };

  return renderElement("div", mergeProps(own, props), render);
}
