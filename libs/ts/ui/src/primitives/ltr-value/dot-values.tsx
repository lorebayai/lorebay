import { Fragment, type ReactNode } from "react";

/** A "value · value" line. Each value keeps its own direction and its place.
 * `leads` leaves the first one open, so that a cut line takes its direction from it. */
export function DotValues({
  values,
  leads = false,
}: {
  values: readonly ReactNode[];
  leads?: boolean;
}) {
  return values.filter(Boolean).map((value, index) => (
    <Fragment key={index}>
      {index > 0 && " · "}
      {leads && index === 0 ? value : <bdi>{value}</bdi>}
    </Fragment>
  ));
}
