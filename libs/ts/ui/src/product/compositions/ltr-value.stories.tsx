import type { Meta, StoryObj } from "@storybook/react-vite";
import { ArrowLeft } from "lucide-react";
import { Icon } from "../../icon";
import { Link } from "../../primitives/link";
import { LtrValue } from "../../primitives/ltr-value";
import { rightToLeft } from "@lorebay/ui/story-data";

const meta = {
  title: "Product/Compositions/LtrValue",
} satisfies Meta;
export default meta;
type Story = StoryObj<typeof meta>;

export const RightToLeft: Story = {
  globals: { direction: "rtl" },
  render: () => (
    <main style={{ maxInlineSize: "var(--space-reading-max)" }}>
      <Link href="#requests">
        <Icon icon={ArrowLeft} mirrored /> {rightToLeft.back}
      </Link>
      <h1 dir="auto">{rightToLeft.titles.withQuote}</h1>
      <h2 dir="auto">{rightToLeft.titles.short}</h2>
      <p dir="auto">{rightToLeft.titles.long}</p>
      <ul>
        {rightToLeft.people.map((person) => (
          <li key={person} dir="auto">
            {person}
          </li>
        ))}
      </ul>
      {rightToLeft.quotes.map((quote) => (
        <blockquote key={quote} dir="auto">
          {quote}
        </blockquote>
      ))}
      {rightToLeft.paragraphs.map((text) => (
        <p key={text} dir="auto">
          {text}
        </p>
      ))}
      {rightToLeft.mixedLines.map((line) => (
        <p key={line.value} dir="auto">
          {line.text}: <LtrValue>{line.value}</LtrValue>.
        </p>
      ))}
    </main>
  ),
};
