import { AddressStateView } from "../../shell/not-found/address-state-view";

export default function TaskPanelNotFound() {
  return (
    <div data-side-panel-no-expand="">
      <AddressStateView state="unknown" headingLevel={2} />
    </div>
  );
}
