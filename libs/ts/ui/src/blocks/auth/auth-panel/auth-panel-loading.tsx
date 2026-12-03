import { Skeleton } from "../../../primitives/skeleton";
import {
  FullPageLoadingControl,
  FullPageLoadingTitle,
} from "../../../primitives/skeleton/full-page-loading";
import { AuthPanel } from "./auth-panel";
import styles from "./auth-panel.module.css";

export function AuthPanelLoading({
  label,
  fields = 2,
  providers = true,
}: {
  label: string;
  fields?: number;
  providers?: boolean;
}) {
  return (
    <AuthPanel
      aria-busy
      fullScreen
      title={<FullPageLoadingTitle label={label} />}
      status={label}
    >
      <div className={styles.loadingRows}>
        {providers && (
          <>
            <FullPageLoadingControl />
            <FullPageLoadingControl />
          </>
        )}
        {Array.from({ length: fields }, (_, field) => (
          <div key={field} className={styles.loadingField}>
            <Skeleton className={styles.loadingLabel} />
            <FullPageLoadingControl />
          </div>
        ))}
      </div>
      <FullPageLoadingControl />
    </AuthPanel>
  );
}
