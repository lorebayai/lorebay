import { Button } from "@lorebay/ui/button";
import { useState } from "react";
import { expect, within } from "storybook/test";
import { focusedPassedOnQuestion } from "../../../../sample/focused-request";
import {
  handoffSupportRecipient as first,
  handoffOperationsRecipient as second,
  requests,
} from "../../../../sample/inbox";
import { requiredFixture } from "../../../../sample/required-fixture";
import {
  RequestManagementForm,
  RequestManagementMenu,
  type ManagementMode,
  type RequestManagementProps,
} from "../../../spaces/requests/hand-off/hand-off-view";
import { ReassignRequestStory } from "../../../../sample/space-story-route";
import type { Meta, StoryObj } from "@storybook/react-vite";
import type { InboxStoryState } from "../../../../sample/inbox";
import { InboxStory } from "../../../../sample/inbox-story";

const meta = {
  title: "Spaces/Requests/Hand off/Inbox",
  component: InboxStory,
  parameters: { layout: "fullscreen" },
  args: { state: "default" },
} satisfies Meta<typeof InboxStory>;
export default meta;
type Story = StoryObj<typeof meta>;

function scenario(state: InboxStoryState, phone = false, name?: string): Story {
  return {
    name,
    args: { state, phone },
    globals: phone
      ? { viewport: { value: "phone", isRotated: false } }
      : undefined,
  };
}

export const HandOff = {
  ...scenario("hand-off"),
  name: "Hand off a request",
};

export const HandOffPhone = {
  ...scenario("hand-off", true),
  name: "Hand off on a phone",
};

export const AnswerLater = {
  ...scenario("answer-later"),
  name: "Answer later",
};

export const AnswerLaterPhone = {
  ...scenario("answer-later", true),
  name: "Answer later on a phone",
};

function reassign(readerId: string, phone: boolean, name: string): Story {
  return {
    ...scenario("default", phone, name),
    args: { state: "default", readerId, phone },
    render: ({ readerId: reader = readerId, phone = false }) => (
      <ReassignRequestStory phone={phone} readerId={reader} />
    ),
  };
}

export const Reassign: Story = {
  ...reassign(
    "priya",
    false,
    "Reassign as a space Admin, then More request actions and Hand off…",
  ),
  name: "Reassign as a space Admin, then More request actions and Hand off…",
};
export const ReassignOwner: Story = {
  ...reassign(
    "miles",
    false,
    "Reassign as a space Owner, then More request actions and Hand off…",
  ),
  name: "Reassign as a space Owner, then More request actions and Hand off…",
};
export const ReassignPhone: Story = {
  ...reassign(
    "priya",
    true,
    "Reassign on a phone, then More request actions and Hand off…",
  ),
  name: "Reassign on a phone, then More request actions and Hand off…",
};
export const ReassignOwnerPhone: Story = {
  ...reassign("miles", true, "Reassign as a space Owner on a phone"),
  name: "Reassign as a space Owner on a phone",
};

const question = requiredFixture(
  requests.find(({ id }) => id === "R-31"),
  "the Crew FAQ question",
);
const otherQuestion = requiredFixture(
  requests.find(({ id }) => id === "R-32"),
  "the launch email question",
);

function TeamHandoff({
  phone = false,
  menuInitially = false,
}: {
  phone?: boolean;
  menuInitially?: boolean;
}) {
  const [mode, setMode] = useState<ManagementMode>("menu");
  const [eligible, setEligible] = useState([first, second]);
  const [request, setRequest] = useState(question);
  const [transferred, setTransferred] = useState<{
    id: string;
    person: string;
    reason: string;
  }>();
  const props: RequestManagementProps = {
    request,
    phone,
    days: [],
    mode,
    openInitially: menuInitially,
    onMode: setMode,
    transfer: { intent: "hand-off", eligible },
    onTransfer: (person, reason) => {
      if (eligible.some(({ id }) => id === person))
        setTransferred({ id: request.id, person, reason });
    },
    onLater: () => undefined,
  };
  return (
    <>
      <Button
        onClick={() => {
          setEligible([first]);
        }}
      >
        Remove operations recipient
      </Button>
      <Button
        onClick={() => {
          setEligible([first, second]);
        }}
      >
        Restore operations recipient
      </Button>
      <Button
        onClick={() => {
          setRequest(otherQuestion);
          setMode("hand-off");
        }}
      >
        Open the other question
      </Button>
      <RequestManagementMenu key={request.id} {...props} />
      <RequestManagementForm key={request.id} {...props} />
      {transferred && (
        <output aria-label="Handed off request">
          {transferred.id}: {transferred.person}. {transferred.reason}
        </output>
      )}
    </>
  );
}

export const RequestActionsMenu: Story = {
  name: "More request actions",
  render: () => <TeamHandoff menuInitially />,
};

export const HandOffRecipientIdentity: Story = {
  name: "Hand off when two recipients have the same name",
  render: () => <TeamHandoff />,
  play: async ({ canvas, canvasElement, userEvent }) => {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      canvas.getByRole("button", { name: "More request actions" }),
    );
    await userEvent.click(
      await page.findByRole("menuitem", { name: "Hand off…" }),
    );
    const recipient = () => canvas.getByRole("combobox", { name: "Hand to" });
    async function chooseOperations() {
      await userEvent.click(recipient());
      await userEvent.click(
        await page.findByRole("option", { name: /maya-operations/ }),
      );
    }
    await chooseOperations();
    const reason = canvas.getByRole("textbox", { name: "Why" });
    await userEvent.type(reason, "Operations has the launch records.");
    await userEvent.click(
      canvas.getByRole("button", { name: "Remove operations recipient" }),
    );
    await expect(recipient()).toHaveTextContent("Choose a person");
    await expect(reason).toHaveValue("Operations has the launch records.");
    await userEvent.click(
      canvas.getByRole("button", { name: "Restore operations recipient" }),
    );
    await expect(recipient()).toHaveTextContent("Choose a person");
    await expect(
      canvas.getByRole("button", { name: "Hand to" }),
    ).toBeDisabled();
    await chooseOperations();
    await userEvent.click(
      canvas.getByRole("button", {
        name: /Hand to \u2068?Maya Chen\u2069?.*maya-operations/u,
      }),
    );
    await expect(canvas.getByLabelText("Handed off request")).toHaveTextContent(
      "R-31: maya-operations. Operations has the launch records.",
    );
    await userEvent.click(
      canvas.getByRole("button", { name: "Open the other question" }),
    );
    await expect(canvas.getByRole("textbox", { name: "Why" })).toHaveValue("");
  },
};

export const PassedOnAfterDeparture: Story = {
  name: "Passed on after departure",
  args: {
    state: "default",
    request: { movedReason: focusedPassedOnQuestion.movedReason },
  },
};

export const PassedOnAfterDeparturePhone: Story = {
  name: "Passed on after departure on a phone",
  args: {
    state: "default",
    phone: true,
    request: { movedReason: focusedPassedOnQuestion.movedReason },
  },
  globals: { viewport: { value: "phone", isRotated: false } },
};
