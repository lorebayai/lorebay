import type { Meta, StoryObj } from "@storybook/react-vite";
import { Layers, Lock, UserPlus, Users } from "lucide-react";
import { useId, useState } from "react";
import { Button } from "../button";
import { RadioExampleFrame } from "./radio-group.examples";
import styles from "./radio-group-examples.module.css";
import {
  NativeRadioGroup,
  Radio,
  RadioGroup,
  RadioIndicator,
  RadioOption,
} from "./radio-group";

const meta = {
  title: "Primitives/RadioGroup",
  component: RadioGroup,
  tags: ["autodocs"],
  parameters: { layout: "padded" },
} satisfies Meta<typeof RadioGroup>;

export default meta;
type Story = StoryObj<typeof meta>;

function RoleRows() {
  const legend = useId();
  return (
    <RadioExampleFrame heading="Add to Ops & support" icon={UserPlus}>
      <div>
        <span id={legend} className={styles.legend}>
          Role
        </span>
        <RadioGroup
          name="role"
          aria-labelledby={legend}
          defaultValue="contributor"
        >
          <RadioOption
            value="owner"
            label="Owner"
            description="Everything in the space"
            disabled
            disabledReason="Only Owners can make Owners."
          />
          <RadioOption
            value="admin"
            label="Admin"
            description="Manages the space and its people"
          />
          <RadioOption
            value="contributor"
            label="Contributor"
            description="Works in the space"
          />
          <RadioOption value="viewer" label="Viewer" description="Reads only" />
        </RadioGroup>
      </div>
    </RadioExampleFrame>
  );
}

function VisibilityCards({
  phone = false,
  worst = false,
}: {
  phone?: boolean;
  worst?: boolean;
}) {
  const legend = useId();
  return (
    <RadioExampleFrame heading="New space" icon={Layers} phone={phone}>
      <div>
        <span id={legend} className={styles.legend}>
          Who can find it
        </span>
        <RadioGroup
          name="visibility"
          aria-labelledby={legend}
          defaultValue="open"
          variant="cards"
          size={phone ? "phone" : "default"}
        >
          <RadioOption
            value="open"
            label={
              worst
                ? "Open to Rowanfield Holdings International Research & Development"
                : "Open"
            }
            icon={Users}
            description={
              worst
                ? "Anyone in RowanfieldHoldingInternationalResearchAndDevelopment can find and join it."
                : "Anyone in Rowanfield can find and join it."
            }
          />
          <RadioOption
            value="private"
            label="Private"
            icon={Lock}
            description="Only people you add can see it."
          />
        </RadioGroup>
      </div>
    </RadioExampleFrame>
  );
}

function NativeFormExample() {
  const [submitted, setSubmitted] = useState<string>();
  return (
    <form
      className={styles.form}
      onSubmit={(event) => {
        event.preventDefault();
        const value = new FormData(event.currentTarget).get("visibility");
        setSubmitted(typeof value === "string" ? value : undefined);
      }}
      onReset={() => {
        setSubmitted(undefined);
      }}
    >
      <RadioGroup name="visibility" aria-label="Who can find it" required>
        <RadioOption
          value="open"
          label="Open"
          description="Anyone in Rowanfield can find and join it."
        />
        <RadioOption
          value="private"
          label="Private"
          description="Only people you add can see it."
        />
      </RadioGroup>
      <RadioGroup
        name="archived-visibility"
        aria-label="Archived space visibility"
        disabled
        defaultValue="private"
      >
        <label>
          <Radio value="private">
            <RadioIndicator />
          </Radio>
          {" Private"}
        </label>
      </RadioGroup>
      <div className={styles.actions}>
        <Button type="submit">Save</Button>
        <Button type="reset" variant="secondary">
          Reset
        </Button>
      </div>
      <output aria-live="polite">
        {submitted && `Saved visibility: ${submitted}`}
      </output>
    </form>
  );
}

export const StackedRows: Story = { render: () => <RoleRows /> };
export const VisibilityChoices: Story = { render: () => <VisibilityCards /> };
export const OnPhone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => <VisibilityCards phone />,
};
export const WorstCase: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => <VisibilityCards phone worst />,
};
export const NativeForm: Story = { render: () => <NativeFormExample /> };

function WithoutScriptRows() {
  const legend = useId();
  return (
    <form>
      <span id={legend} className={styles.legend}>
        Works in
      </span>
      <NativeRadioGroup
        name="namespace"
        aria-labelledby={legend}
        defaultValue="rowanfield"
        options={[
          { value: "rowanfield", label: "Rowanfield" },
          { value: "pinecrest", label: "Pinecrest" },
          { value: "elena", label: "elena, your Personal namespace" },
        ]}
      />
    </form>
  );
}
export const WithoutScript: Story = { render: () => <WithoutScriptRows /> };
export const WithoutScriptRightToLeft: Story = {
  render: () => (
    <div dir="rtl">
      <WithoutScriptRows />
    </div>
  ),
};
