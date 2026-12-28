import { Bar, BarChart, Cell, LabelList, XAxis, YAxis } from "recharts";
import type { CostBar } from "@/lib/job-cost";
import { type ChartConfig, ChartContainer, ChartTooltip } from "@/ui/chart";

type Props = {
  bars: CostBar[];
  // Names the drawing for screen readers.
  label: string;
};

const BAR_HEIGHT = 28;
const PADDING = 16;

type TipProps = {
  active?: boolean;
  payload?: ReadonlyArray<{ payload: CostBar }>;
};

// The hover box: the bar's label, then its detail lines.
function Tip({ active, payload }: TipProps) {
  const bar = payload?.[0]?.payload;
  if (!active || !bar) return null;
  return (
    <div className="grid gap-0.5 rounded-lg border bg-popover px-2.5 py-1.5 text-xs text-popover-foreground shadow-md">
      <span className="font-medium">{bar.label}</span>
      {bar.detail.map((line) => (
        <span key={line} className="text-muted-foreground">
          {line}
        </span>
      ))}
    </div>
  );
}

// The bars of one view. A bar without a price has length zero and says so in its text.
export function CostChart({ bars, label }: Props) {
  // Each bar takes its colour from a custom property named by its index. A role from the log
  // can hold any character, so its key is never used as a CSS name.
  const config: ChartConfig = Object.fromEntries(
    bars.map((bar, index) => [`bar-${index}`, { label: bar.label, color: bar.color }]),
  );
  const data = bars.map((bar) => ({ ...bar, value: bar.micro ?? 0 }));
  return (
    <>
      <figure aria-label={label}>
        <ChartContainer
          config={config}
          className="aspect-auto w-full"
          style={{ height: bars.length * BAR_HEIGHT + PADDING }}
        >
          <BarChart
            accessibilityLayer
            data={data}
            layout="vertical"
            margin={{ top: PADDING / 2, bottom: PADDING / 2, left: 0, right: 120 }}
          >
            <YAxis
              type="category"
              dataKey="label"
              width={100}
              tickLine={false}
              axisLine={false}
              interval={0}
            />
            <XAxis type="number" hide domain={[0, (max: number) => Math.max(max, 1)]} />
            <ChartTooltip cursor={false} content={<Tip />} />
            <Bar dataKey="value" radius={3} isAnimationActive={false}>
              {data.map((bar, index) => (
                <Cell key={bar.key} fill={`var(--color-bar-${index})`} />
              ))}
              <LabelList dataKey="text" position="right" className="fill-foreground" />
            </Bar>
          </BarChart>
        </ChartContainer>
      </figure>
      <ul className="sr-only">
        {bars.map((bar) => (
          <li key={bar.key}>
            {bar.label}: {bar.text}
          </li>
        ))}
      </ul>
    </>
  );
}
