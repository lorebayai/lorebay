import { Fragment } from "react";

/** A host that breaks at its dots, so each label stays whole. */
export function HostText({ host }: { host: string }) {
  return host.split(".").map((label, index) => (
    <Fragment key={index}>
      {index > 0 && (
        <>
          <wbr />.
        </>
      )}
      {label}
    </Fragment>
  ));
}
