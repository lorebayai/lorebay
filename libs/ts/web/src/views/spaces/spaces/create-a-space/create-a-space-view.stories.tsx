import { expect, userEvent, within } from "storybook/test";
import { PersonalSpaceDestination } from "../../../../sample/personal-space-route";
import { useSpaceStoryNavigation } from "../../../../sample/space-story-route";
import { useSpaceStorySession } from "../../../../sample/story-session";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { DirectoryStory } from "../../../../sample/directory-story";

const meta = {
  title: "Spaces/Spaces/Create a space",
  component: DirectoryStory,
  parameters: { layout: "fullscreen" },
  args: { state: "default" },
} satisfies Meta<typeof DirectoryStory>;
export default meta;
type Story = StoryObj<typeof meta>;

export const Create: Story = { name: "Create", args: { state: "create" } };

export const CreatePhone: Story = {
  name: "Create on a phone",
  args: { state: "create", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const AddressTaken: Story = {
  name: "Address taken",
  args: { state: "address-taken" },
};

export const AddressTakenPhone: Story = {
  name: "Address taken on a phone",
  args: { state: "address-taken", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const CreatePersonal: Story = {
  name: "Create Personal",
  args: { state: "create-personal" },
};

export const CreatePersonalPhone: Story = {
  name: "Create Personal Phone",
  args: { state: "create-personal", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

function FirstSpaceCreation({ phone = false }: { phone?: boolean }) {
  const session = useSpaceStorySession([], undefined, "no-space");
  const [href, navigate] = useSpaceStoryNavigation(
    session.personalNamespace.href,
  );
  return (
    <PersonalSpaceDestination
      href={href ?? session.personalNamespace.href}
      phone={phone}
      session={session}
      navigate={navigate}
      onBack={() => {
        navigate(session.personalNamespace.href);
      }}
    />
  );
}

async function createFirstSpace({
  canvasElement,
}: {
  canvasElement: HTMLElement;
}) {
  const page = within(canvasElement.ownerDocument.body);
  await userEvent.click(
    await page.findByRole("button", { name: /create a space/i }),
  );
  const form = within(
    await page.findByRole("dialog", { name: "Create a space" }),
  );
  await userEvent.type(
    form.getByRole("textbox", { name: "Name" }),
    "Field research",
  );
  await userEvent.click(form.getByRole("button", { name: "Create space" }));
  await expect(
    await page.findByRole("heading", { name: "Field research" }),
  ).toBeVisible();
}

export const FirstSpace: Story = {
  name: "A personal namespace’s first space",
  render: () => <FirstSpaceCreation />,
  play: createFirstSpace,
};

export const FirstSpacePhone: Story = {
  name: "A personal namespace’s first space on a phone",
  render: () => <FirstSpaceCreation phone />,
  globals: { viewport: { value: "phone", isRotated: false } },
  play: createFirstSpace,
};

export const Creating: Story = {
  name: "Creating",
  args: { state: "creating" },
};

export const CreatingPhone: Story = {
  name: "Creating on a phone",
  args: { state: "creating", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const AddressTakenElsewhere: Story = {
  name: "Address taken by someone else",
  args: { state: "address-taken-elsewhere" },
  play: async ({ canvasElement }) => {
    const page = within(canvasElement.ownerDocument.body);
    const form = within(
      await page.findByRole("dialog", { name: "Create a space" }),
    );
    await userEvent.click(
      form.getByRole("button", { name: /Try field-planning-2/u }),
    );
    const addressInput = form.getByRole("textbox", { name: "Address" });
    await expect(addressInput).toHaveValue("field-planning-2");
    await expect(addressInput).toHaveFocus();
  },
};

export const AddressTakenElsewherePhone: Story = {
  name: "Address taken by someone else on a phone",
  args: { state: "address-taken-elsewhere", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const SuggestAddressFromName: Story = {
  name: "Address suggested from any script",
  args: { state: "create" },
  play: async ({ canvasElement }) => {
    const page = within(canvasElement.ownerDocument.body);
    const form = within(
      await page.findByRole("dialog", { name: "Create a space" }),
    );
    const nameInput = form.getByRole("textbox", { name: "Name" });
    await userEvent.clear(nameInput);
    await userEvent.type(nameInput, "Großbäckerei");
    await expect(form.getByText(/grossbackerei/u)).toBeVisible();
    await userEvent.clear(nameInput);
    await userEvent.type(nameInput, "東京チーム");
    const addressInput = form.getByRole("textbox", { name: "Address" });
    await expect(addressInput).toBeVisible();
    await expect(addressInput).toHaveValue("space");
    await expect(addressInput).toBeEnabled();
    await expect(
      form.getByText(
        "Choose a web address. This name has no Latin letters or numbers.",
      ),
    ).toBeVisible();
    await userEvent.clear(nameInput);
    await userEvent.type(nameInput, "Field research");
    await expect(
      form.getByRole("button", { name: "Change address" }),
    ).toBeVisible();
  },
};
