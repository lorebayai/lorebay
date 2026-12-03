import type { Meta, StoryObj } from "@storybook/react-vite";
import {
  Accordion,
  AccordionItem,
  AccordionHeader,
  AccordionTrigger,
  AccordionPanel,
} from "./accordion";
import type { AccordionProps } from "./accordion";
const questions = [
  {
    value: "digest",
    question: "Can Rowanfield change its digest interval?",
    answer:
      "Choose Daily, Weekly or Monthly in notification settings. Review the preview before you save changes.",
  },
  {
    value: "usage",
    question: "How does agent usage work?",
    answer:
      "The usage page shows usage by day, with requests, tokens and cost so you can review the team's spend.",
  },
  {
    value: "members",
    question: "Who can add people to a space?",
    answer:
      "A space's Owners and Admins add people. Check their Space role before you add them.",
  },
];
function Questions({
  items = questions,
  ...props
}: AccordionProps & { items?: typeof questions }) {
  return (
    <Accordion {...props}>
      {items.map((item) => (
        <AccordionItem value={item.value} key={item.value}>
          <AccordionHeader>
            <AccordionTrigger>{item.question}</AccordionTrigger>
          </AccordionHeader>
          <AccordionPanel>{item.answer}</AccordionPanel>
        </AccordionItem>
      ))}
    </Accordion>
  );
}

const meta = {
  title: "Primitives/Accordion",
  component: Accordion,
  tags: ["autodocs"],
} satisfies Meta<typeof Accordion>;
export default meta;
type Story = StoryObj<typeof meta>;
export const Default: Story = {
  args: { defaultValue: ["digest"] },
  render: (args) => <Questions {...args} />,
};
export const Multiple: Story = {
  args: { multiple: true, defaultValue: ["digest", "usage"] },
  render: (args) => <Questions {...args} />,
};
export const Disabled: Story = {
  args: { disabled: true },
  render: (args) => <Questions {...args} />,
};
export const LongContent: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  args: { defaultValue: ["usage"] },
  render: (args) => (
    <Questions
      {...args}
      items={questions.map((item) =>
        item.value === "usage"
          ? {
              ...item,
              question:
                "How does agent usage work for Rowanfield when reviewing the team's requests, tokens and cost?",
              answer:
                "The usage page shows usage by day, with requests, tokens and cost so you can review the team's spend. Choose Daily, Weekly or Monthly in notification settings. Review the preview before you save changes.",
            }
          : item,
      )}
    />
  ),
};
