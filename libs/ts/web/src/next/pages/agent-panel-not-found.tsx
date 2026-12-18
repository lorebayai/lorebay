import { AddressStateView } from "../../shell/not-found/address-state-view";

/** Not-found view rendered inside the `@panel` agent overlay with Expand hidden. */
export default function AgentPanelNotFound() {
  return (
    <div data-side-panel-no-expand="">
      <AddressStateView state="unknown" headingLevel={2} />
    </div>
  );
}
