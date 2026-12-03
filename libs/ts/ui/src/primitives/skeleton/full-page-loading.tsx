import { VisuallyHidden } from "../visually-hidden";
import { Skeleton } from "./skeleton";
import styles from "./full-page-loading.module.css";

export function FullPageLoadingTitle({ label }: { label: string }) {
  return (
    <>
      <VisuallyHidden>{label}</VisuallyHidden>
      <Skeleton render={<span />} className={styles.title} />
    </>
  );
}

export function FullPageLoadingControl() {
  return <Skeleton shape="block" className={styles.control} />;
}
