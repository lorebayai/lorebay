import type { Meta, StoryObj } from "@storybook/react-vite";
import { Button } from "../../../primitives/button";
import { Link } from "../../../primitives/link";
import { CheckEmail } from "./check-email";

const meta = {
  title: "Blocks/Auth/CheckEmail",
  component: CheckEmail,
  tags: ["autodocs"],
  args: {
    title: "Check your email",
    description:
      "Use the link sent to elena@rowanfield.example to finish signing up.",
    children: (
      <Button variant="primary" size="lg">
        Resend email
      </Button>
    ),
    footer: <Link href="/sign-in">Back to sign in</Link>,
  },
} satisfies Meta<typeof CheckEmail>;

export default meta;
type Story = StoryObj<typeof meta>;

export const SignUp: Story = {};

export const PasswordReset: Story = {
  args: {
    description:
      "Use the link sent to elena@rowanfield.example to reset your password.",
  },
};

export const OnPhone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  parameters: { viewport: { defaultViewport: "phone" } },
};

export const LongContent: Story = {
  args: {
    description:
      "Use the link sent to elena.ortiz-launch@rowanfield.example to confirm your email and finish signing up for your Rowanfield account.",
  },
  globals: { viewport: { value: "phone", isRotated: false } },
  parameters: { viewport: { defaultViewport: "phone" } },
};
