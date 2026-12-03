import type { Meta, StoryObj } from "@storybook/react-vite";
import {
  Table,
  TableHeader,
  TableBody,
  TableRow,
  TableHead,
  TableCell,
} from "./table";
import type { TableProps } from "./table";
import { MembersExample } from "./table-members.example";
const usage = [
  {
    day: "Nov 16",
    requests: "2,416",
    tokens: "184,200",
    cost: "$1.84",
  },
  {
    day: "Nov 15",
    requests: "1,980",
    tokens: "162,700",
    cost: "$1.63",
  },
  {
    day: "Nov 14",
    requests: "3,104",
    tokens: "251,800",
    cost: "$2.52",
  },
  {
    day: "Nov 13",
    requests: "2,640",
    tokens: "210,400",
    cost: "$2.10",
  },
  {
    day: "Nov 12",
    requests: "2,810",
    tokens: "229,600",
    cost: "$2.30",
  },
  {
    day: "Nov 11",
    requests: "1,760",
    tokens: "142,300",
    cost: "$1.42",
  },
  {
    day: "Nov 10",
    requests: "2,120",
    tokens: "177,100",
    cost: "$1.77",
  },
  {
    day: "Nov 9",
    requests: "2,420",
    tokens: "194,200",
    cost: "$1.94",
  },
  {
    day: "Nov 8",
    requests: "1,510",
    tokens: "122,800",
    cost: "$1.23",
  },
];
function Usage({
  selected = false,
  scrolling = false,
  ...props
}: TableProps & { selected?: boolean; scrolling?: boolean }) {
  return (
    <Table variant="framed" {...props} aria-label="Agent usage by day">
      <caption>Rowanfield agent usage</caption>
      <TableHeader>
        <TableRow>
          <TableHead>Day</TableHead>
          <TableHead align="end">Requests</TableHead>
          <TableHead align="end">Tokens</TableHead>
          <TableHead align="end">Cost</TableHead>
        </TableRow>
      </TableHeader>
      <TableBody>
        {(scrolling ? usage : usage.slice(0, 3)).map((row) => (
          <TableRow
            key={row.day}
            selected={selected && row.day === usage[0]?.day}
          >
            <TableCell>{row.day}</TableCell>
            <TableCell align="end">{row.requests}</TableCell>
            <TableCell align="end">{row.tokens}</TableCell>
            <TableCell align="end">{row.cost}</TableCell>
          </TableRow>
        ))}
      </TableBody>
    </Table>
  );
}

const meta = {
  title: "Primitives/Table",
  component: Table,
  tags: ["autodocs"],
} satisfies Meta<typeof Table>;
export default meta;
type Story = StoryObj<typeof meta>;
export const Stacked: Story = { render: () => <MembersExample /> };
export const WorstCase: Story = {
  render: () => <MembersExample view="worst" />,
};
export const ReadOnly: Story = {
  render: () => <MembersExample view="read-only" />,
};
export const Loading: Story = {
  render: () => <MembersExample view="loading" />,
};
export const StackedOnPhone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => <MembersExample phone />,
};
export const WorstCaseOnPhone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => <MembersExample phone view="worst" />,
};
export const Default: Story = { render: (args) => <Usage {...args} /> };
export const Selected: Story = {
  render: (args) => <Usage {...args} selected />,
};
export const Scrolling: Story = {
  render: (args) => <Usage {...args} scrolling />,
};
export const OnPhone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: (args) => <Usage {...args} scrolling />,
};
export const LongContent: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: (args) => (
    <Table
      variant="framed"
      {...args}
      aria-label="Usage for Incident review: dispatch outage"
    >
      <TableHeader>
        <TableRow>
          <TableHead>Page</TableHead>
          <TableHead align="end">Tokens</TableHead>
        </TableRow>
      </TableHeader>
      <TableBody>
        <TableRow>
          <TableCell>
            Incident review: dispatch outage and follow-up actions for
            Rowanfield
          </TableCell>
          <TableCell align="end">184,200</TableCell>
        </TableRow>
      </TableBody>
    </Table>
  ),
};
