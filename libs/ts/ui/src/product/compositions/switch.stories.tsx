import type { Meta, StoryObj } from "@storybook/react-vite";
import { SettingsSwitchExample } from "../../primitives/switch/switch.examples";
import { scenarioPeople } from "../story-data/scenario-cast";
import { world } from "../story-data/world";
import { PhoneToastShell } from "./toast.examples";

function SettingsSwitchComposition({
  phone = false,
  worst = false,
}: {
  phone?: boolean;
  worst?: boolean;
}) {
  const admin = world.people.find(({ id }) => id === "alex");
  if (!admin) throw new Error("The settings example needs a sample admin.");

  return (
    <SettingsSwitchExample
      managedBy={worst ? scenarioPeople.maximiliana.name : admin.name}
      longContent={worst}
      renderFrame={
        phone
          ? (body, region) => (
              <PhoneToastShell
                tab="Me"
                push={{ back: "Me", title: "Settings" }}
                region={region}
              >
                {body}
              </PhoneToastShell>
            )
          : undefined
      }
    />
  );
}

const meta = {
  title: "Product/Compositions/Switch",
  component: SettingsSwitchComposition,
} satisfies Meta<typeof SettingsSwitchComposition>;
export default meta;

export const Settings: StoryObj<typeof meta> = {};

export const OnPhone: StoryObj<typeof meta> = {
  args: { phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
  parameters: { layout: "fullscreen" },
};

export const LongContentOnPhone: StoryObj<typeof meta> = {
  ...OnPhone,
  args: { phone: true, worst: true },
};
