import { SiteHeader, SiteHeaderLink } from "@lorebay/ui/site-header";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { useState } from "react";
import { expect, fn, within } from "storybook/test";

import { languageOptions } from "../../../../language-options";
import { LanguageForm } from "./language-form";

const options = languageOptions(["en", "qaa"]);

function HeaderWithLanguagePicker({
  onSelect,
}: {
  onSelect: (tag: string) => void;
}) {
  const [selected, setSelected] = useState("");
  return (
    <SiteHeader
      home={<a href="#home" />}
      navigationLabel="Main"
      menuLabel="Menu"
      actions={
        <LanguageForm
          header
          options={options}
          selected={selected}
          action={(form) => {
            const choice = form.get("language");
            if (typeof choice !== "string") return;
            setSelected(choice);
            onSelect(choice);
          }}
        />
      }
    >
      <SiteHeaderLink href="#setup">Setup guide</SiteHeaderLink>
    </SiteHeader>
  );
}

const meta = {
  title: "Marketing/SiteHeader",
  component: HeaderWithLanguagePicker,
  parameters: { layout: "fullscreen" },
  tags: ["rtl"],
} satisfies Meta<typeof HeaderWithLanguagePicker>;

export default meta;

export const WithLanguagePicker: StoryObj<typeof meta> = {
  args: { onSelect: fn() },
  play: async ({ args, canvas, canvasElement, userEvent }) => {
    const menu = canvas.queryByRole("button", { name: "Menu" });
    if (menu) await userEvent.click(menu);

    const document = canvasElement.ownerDocument;
    const page = within(document.body);
    const picker = page.getByRole("combobox", { name: "Language" });
    await expect(picker).toBeVisible();
    await expect(
      page.queryByRole("button", { name: "Save" }),
    ).not.toBeInTheDocument();
    await userEvent.selectOptions(picker, "qaa");
    await expect(args.onSelect).toHaveBeenCalledWith("qaa");
    const ids = [...document.querySelectorAll("[id]")].map(({ id }) => id);
    await expect(ids).toHaveLength(new Set(ids).size);
  },
};
