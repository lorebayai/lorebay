import { useId } from "react";
import { userEvent, within } from "storybook/test";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectLabel,
  SelectList,
  SelectSeparator,
  SelectTrigger,
  SelectValue,
} from "./select";
import styles from "./select.stories.module.css";

export const longSpace = "Partner Operations and Vendor Compliance (EMEA)";
const longOrganization =
  "Rowanfield Holdings International Research & Development";
const longDomain = "rowanfield-holdings-international.example";

export const phoneGlobals = { viewport: { value: "phone", isRotated: false } };

export async function openApprovalSelect({
  canvasElement,
}: {
  canvasElement: HTMLElement;
}) {
  await userEvent.click(
    within(canvasElement).getByRole("combobox", { name: /^Who can join/ }),
  );
}

export function ApprovalSelect({
  space = "Customer research",
  organization = "Rowanfield",
  alternateOrganization = longOrganization,
  domain,
  worst = false,
  phone = false,
  open = false,
  disabled = false,
}: {
  space?: string;
  organization?: string;
  alternateOrganization?: string;
  domain?: string;
  worst?: boolean;
  phone?: boolean;
  open?: boolean;
  disabled?: boolean;
}) {
  const title = `Who can join ${space}`;
  const titleId = useId();
  const options = [
    {
      value: "anyone",
      label: `Anyone in ${worst ? alternateOrganization : organization}`,
      description: "Joins at once.",
    },
    {
      value: "lead",
      label: "With a lead's OK",
      description: "A lead approves each join.",
    },
    {
      value: "added",
      label: "Added by leads",
      description: "Leads add people.",
    },
    {
      value: "domain",
      label: `Only ${domain ?? (worst ? longDomain : "rowanfield.example")} addresses`,
      description: "Needs a verified domain.",
      disabled: true,
    },
  ];
  return (
    <Select
      items={options}
      name="joining"
      defaultValue={worst ? "anyone" : "lead"}
      defaultOpen={open && !phone}
      disabled={disabled}
      presentation={phone ? "sheet" : "popover"}
    >
      {!phone && <SelectLabel>{title}</SelectLabel>}
      <SelectTrigger
        variant={phone ? "row" : "field"}
        aria-label={phone ? title : undefined}
      >
        {phone && <span>Who can join</span>}
        <SelectValue />
      </SelectTrigger>
      <SelectContent
        className={phone ? styles.phonePanel : undefined}
        sheetTitle={phone ? <span id={titleId}>{title}</span> : undefined}
      >
        <SelectList
          aria-label={phone ? undefined : title}
          aria-labelledby={phone ? titleId : undefined}
        >
          {options.map((option) => (
            <OptionWithDescription key={option.value} {...option} />
          ))}
        </SelectList>
      </SelectContent>
    </Select>
  );
}

function OptionWithDescription({
  disabled,
  ...props
}: {
  value: string;
  label: string;
  description: string;
  disabled?: boolean;
}) {
  return (
    <>
      {disabled && <SelectSeparator />}
      <SelectItem {...props} disabled={disabled} />
    </>
  );
}
