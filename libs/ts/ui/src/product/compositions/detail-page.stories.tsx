import { refundPolicyDetail } from "../story-data/work-examples";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { DetailPageExample } from "../../patterns/detail-page/detail-page.examples";
import { HarnessLogo } from "../agents/harness-logo";
import { StatusLabel } from "../shared/status-label";
import { agent } from "../story-data/world";

const harbor = agent("Harbor");
if (!harbor) throw new Error("The detail page needs a sample agent.");
const harness = harbor.harness;

const meta = {
  title: "Product/Compositions/DetailPage",
  parameters: { layout: "fullscreen" },
} satisfies Meta;

export default meta;
type Story = StoryObj<typeof meta>;

function RefundPolicyExample({
  panel = false,
  phone = false,
}: {
  panel?: boolean;
  phone?: boolean;
}) {
  return (
    <DetailPageExample
      record={refundPolicyDetail}
      variant={panel || phone ? "facts-strip" : "side-facts"}
      phone={phone}
      status={<StatusLabel object="knowledge" state="to-review" />}
      harness={<HarnessLogo harness={harness} namedBy={null} />}
    />
  );
}

export const RefundPolicy: Story = { render: () => <RefundPolicyExample /> };
export const RefundPolicyInPanel: Story = {
  render: () => <RefundPolicyExample panel />,
};
export const RefundPolicyOnPhone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => <RefundPolicyExample phone />,
};
