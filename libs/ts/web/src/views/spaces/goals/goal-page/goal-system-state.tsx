import { Skeleton } from "@lorebay/ui/skeleton";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import { AddressStateView } from "../../../../shell/not-found/address-state-view";
import css from "./goal-page-view.module.css";

export function GoalSystemState({
  state,
  onBack,
  phone,
}: {
  state: "loading" | "not-found" | "no-access";
  onBack: () => void;
  phone?: boolean;
}) {
  if (state === "loading")
    return (
      <div role="status" aria-busy="true" className={css.loading}>
        <VisuallyHidden render={<h1 />}>Loading the goal…</VisuallyHidden>
        <Skeleton className={css.loadingTitle} />
        <Skeleton className={css.loadingLine} />
        <div aria-hidden="true">
          {[1, 2, 3].map((row) => (
            <div className={css.loadingRow} key={row}>
              <Skeleton shape="circle" />
              <Skeleton className={css.loadingLine} />
            </div>
          ))}
        </div>
      </div>
    );
  return (
    <AddressStateView
      state={state === "no-access" ? "no-access" : "unknown"}
      backLabel="Back to Spaces"
      onBack={onBack}
      phone={phone}
    />
  );
}
