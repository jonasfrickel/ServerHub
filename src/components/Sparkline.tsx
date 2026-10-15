import { useEffect, useRef } from "react";
import uPlot from "uplot";
import "uplot/dist/uPlot.min.css";

interface Props {
  ts: number[];
  values: number[];
  color?: string;
  height?: number;
  /** Fixed y range, e.g. [0, 100] for percentages. */
  range?: [number, number];
  label: string;
}

/** Minimal uPlot sparkline (no axes/legend/cursor). */
export function Sparkline({ ts, values, color = "#22d3ee", height = 26, range, label }: Props) {
  const ref = useRef<HTMLDivElement>(null);
  const plot = useRef<uPlot | null>(null);

  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    const opts: uPlot.Options = {
      width: Math.max(el.clientWidth, 40),
      height,
      legend: { show: false },
      cursor: { show: false },
      select: { show: false, left: 0, top: 0, width: 0, height: 0 },
      axes: [{ show: false }, { show: false }],
      scales: {
        x: { time: true },
        y: range
          ? { range: () => range }
          : { range: (_u, min, max) => [Math.min(0, min), max * 1.1 || 1] },
      },
      series: [
        {},
        {
          stroke: color,
          width: 1.25,
          fill: `${color}22`,
          points: { show: false },
        },
      ],
      padding: [2, 0, 2, 0],
    };
    plot.current = new uPlot(opts, [[], []], el);
    const ro = new ResizeObserver(() => {
      plot.current?.setSize({ width: Math.max(el.clientWidth, 40), height });
    });
    ro.observe(el);
    return () => {
      ro.disconnect();
      plot.current?.destroy();
      plot.current = null;
    };
  }, [color, height, range]);

  useEffect(() => {
    plot.current?.setData([ts, values]);
  }, [ts, values]);

  return <div ref={ref} className="w-full" style={{ height }} role="img" aria-label={label} />;
}
