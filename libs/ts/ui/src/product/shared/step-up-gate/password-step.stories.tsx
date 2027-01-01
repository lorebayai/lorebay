import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect, fn, userEvent, within } from "storybook/test";
import { useState } from "react";
import { Avatar, AvatarFallback } from "../../../primitives/avatar";
import { storyDecision } from "../../story-data/decision-examples";
import { EnlargedText } from "../../story-data/enlarged-text";
import { scenarioPeople } from "../../story-data/scenario-cast";
import { personFirstName } from "../person-initials";
import { LossRows, TakeoverRows } from "../change-summary";
import { QuestionSheet } from "../waiting-card";
import scene from "../waiting-card/question-sheet.stories.module.css";
import { PasswordStep } from "./password-step";

type State = "ready" | "empty" | "refused" | "working";

function PasswordQuestion({
  state = "ready",
  longName = false,
  alternate = true,
  onAttempt,
}: {
  state?: State;
  longName?: boolean;
  alternate?: boolean;
  onAttempt?: () => void;
}) {
  const { removal } = storyDecision;
  const person = longName ? scenarioPeople.maximiliana : removal.person;
  const [password, setPassword] = useState(
    state === "ready" || state === "working" ? "example-password" : "",
  );
  const [refused, setRefused] = useState(state === "refused");
  const [back, setBack] = useState(false);
  return (
    <main className={scene.stage}>
      <QuestionSheet
        asker={removal.asker}
        title={`Remove ${person.name}?`}
        face={
          <Avatar size="lg">
            <AvatarFallback>{person.initial}</AvatarFallback>
          </Avatar>
        }
        footer={
          !back && (
            <PasswordStep
              value={password}
              onValueChange={setPassword}
              onBack={() => {
                setPassword("");
                setBack(true);
              }}
              onSubmit={() => {
                onAttempt?.();
                setPassword("");
                setRefused(true);
              }}
              confirmLabel={`Remove ${personFirstName(person.name)}`}
              loadingLabel="Removing…"
              variant="danger"
              recoveryHref={alternate ? "#recover-password" : undefined}
              googleHref={
                alternate &&
                removal.approver.signsInWith?.some(
                  (method) => method === "google",
                )
                  ? "#verify-with-google"
                  : undefined
              }
              frequencyNote={removal.frequencyNote}
              error={refused ? removal.refused : undefined}
              loading={state === "working"}
            />
          )
        }
      >
        <LossRows items={removal.losses} />
        <TakeoverRows
          people={removal.takeover.map((row) => ({
            ...row,
            face: (
              <Avatar size="md">
                <AvatarFallback>{removal.taker.initial}</AvatarFallback>
              </Avatar>
            ),
          }))}
        />
      </QuestionSheet>
    </main>
  );
}

const meta = {
  title: "Product/Shared/PasswordStep",
  component: PasswordQuestion,
  tags: ["rtl"],
  parameters: { layout: "fullscreen" },
} satisfies Meta<typeof PasswordQuestion>;

export default meta;
type Story = StoryObj<typeof meta>;

const phone = { viewport: { value: "phone", isRotated: false } } as const;
export const Ready: Story = {
  globals: { viewport: { value: "laptop", isRotated: false } },
};
export const ReadyPhone: Story = { globals: phone };
export const ReadyWide: Story = {
  globals: { viewport: { value: "desktop", isRotated: false } },
};
export const Empty: Story = { args: { state: "empty", alternate: false } };
export const Refused: Story = { args: { state: "refused" } };
export const Working: Story = { args: { state: "working" } };
export const LongNameNoPhotoPhone: Story = {
  globals: phone,
  args: { longName: true },
};
export const EnlargedPhone: Story = {
  globals: phone,
  args: { longName: true, state: "refused" },
  decorators: [
    (Story) => (
      <EnlargedText>
        <Story />
      </EnlargedText>
    ),
  ],
};

export const SubmitAndRetry: Story = {
  args: { state: "empty", onAttempt: fn() },
  play: async ({ args, canvasElement }) => {
    const canvas = within(canvasElement);
    const password = canvas.getByLabelText("Your password");
    password.focus();
    await userEvent.keyboard("{Enter}");
    await expect(args.onAttempt).not.toHaveBeenCalled();
    await userEvent.type(password, "example-password{Enter}");
    await expect(args.onAttempt).toHaveBeenCalledTimes(1);
    await expect(canvas.getByRole("alert")).toHaveTextContent(
      storyDecision.removal.refused,
    );
    await expect(password).toHaveValue("");
    await expect(password).toHaveAccessibleDescription(
      storyDecision.removal.refused,
    );
    await userEvent.type(password, "example-password{Enter}");
    await expect(args.onAttempt).toHaveBeenCalledTimes(2);
  },
};
