import { SiteHeader, SiteHeaderLink } from "@lorebay/ui/site-header";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { useState } from "react";
import { expect, within } from "storybook/test";

import { languageOptions } from "../../../../language-options";
import { LanguageForm } from "./language-form";

const options = languageOptions(["en", "qaa"]);

function HeaderWithLanguagePicker() {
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
            if (typeof choice === "string") setSelected(choice);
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
  play: async ({ canvas, canvasElement, userEvent }) => {
    const menu = canvas.queryByRole("button", { name: "Menu" });
    if (menu) await userEvent.click(menu);

    const document = canvasElement.ownerDocument;
    await expect(
      within(document.body).getByRole("combobox", { name: "Language" }),
    ).toBeVisible();
    const ids = [...document.querySelectorAll("[id]")].map(({ id }) => id);
    await expect(ids).toHaveLength(new Set(ids).size);
  },
};
