import { useEffect, useRef } from "react";
import uPlot from "uplot";
import "uplot/dist/uPlot.min.css";

export interface ChartSeries {
  label: string;
  color: string;
  values: (number | null)[];
}

interface Props {
  title: string;
  ts: number[];
  series: ChartSeries[];
  height?: number;
  range?: [number, number];
  format?: (v: number) => string;
}

const AXIS = {
  stroke: "#6b737c",
  grid: { stroke: "#23282e", width: 1 },
  ticks: { stroke: "#23282e" },
};

export function Chart({ title, ts, series, height = 150, range, format }: Props) {
  const ref = useRef<HTMLDivElement>(null);
  const plot = useRef<uPlot | null>(null);
  const seriesKey = series.map((s) => `${s.label}:${s.color}`).join("|");

  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    const fmt = format ?? ((v: number) => v.toFixed(0));
    const opts: uPlot.Options = {
      width: Math.max(el.clientWidth, 100),
      height,
      legend: { show: series.length > 1, live: false },
      cursor: { drag: { x: false, y: false } },
      scales: {
        x: { time: true },
        y: range
          ? { range: () => range }
          : { range: (_u, min, max) => [Math.min(0, min), max * 1.1 || 1] },
      },
      axes: [
        { ...AXIS, font: "10px ui-monospace, monospace" },
        {
          ...AXIS,
          font: "10px ui-monospace, monospace",
          size: 56,
          values: (_u, vals) => vals.map((v) => fmt(v)),
        },
      ],
      series: [
        {},
        ...series.map((s) => ({
          label: s.label,
          stroke: s.color,
          width: 1.5,
          fill: `${s.color}18`,
          points: { show: false },
          value: (_u: uPlot, v: number | null) => (v === null ? "–" : fmt(v)),
        })),
      ],
    };
    plot.current = new uPlot(opts, [[]], el);
    const ro = new ResizeObserver(() =>
      plot.current?.setSize({ width: Math.max(el.clientWidth, 100), height }),
    );
    ro.observe(el);
    return () => {
      ro.disconnect();
      plot.current?.destroy();
      plot.current = null;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [seriesKey, height, range, format]);

  useEffect(() => {
    plot.current?.setData([ts, ...series.map((s) => s.values)] as uPlot.AlignedData);
  }, [ts, series]);

  return (
    <div className="card p-3">
      <div className="text-[11px] uppercase tracking-wide text-muted mb-1">{title}</div>
      <div ref={ref} className="w-full" role="img" aria-label={title} />
    </div>
  );
}
