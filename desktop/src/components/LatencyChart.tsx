import { useState } from "react";

import { useText } from "../lib/i18n";
import type { Latency } from "../lib/types";

const height = 100;

export function LatencyChart({ latency }: { latency: Latency }) {
  const { points } = latency;
  const { t, format } = useText();
  const [selected, setSelected] = useState<number | null>(null);
  const values = points.flatMap((point) => point.latency_ms === null ? [] : [point.latency_ms]);
  const hasDown = points.some((point) => point.down);
  if (!values.length && !hasDown) return <p className="empty-inline">{t.chart.empty}</p>;

  const highest = values.length ? Math.max(...values) : 0;
  const step = [1, 2, 5, 10].map((factor) => factor * 10 ** Math.floor(Math.log10(Math.max(highest, 10) / 2))).find((size) => size * 2 >= highest) ?? highest;
  const y = (value: number) => height - (value / (step * 2)) * height;
  // A gap starts a new line; a point between two gaps is drawn as a short dash so it stays visible.
  const line = points.map((point, index) => {
    if (point.latency_ms === null) return "";
    const start = index === 0 || points[index - 1]?.latency_ms === null;
    const alone = start && (points[index + 1]?.latency_ms ?? null) === null;
    return alone ? `M${index + 0.2} ${y(point.latency_ms)}h0.6` : `${start ? "M" : "L"}${index + 0.5} ${y(point.latency_ms)}`;
  }).join("");
  const describe = (index: number) => {
    const point = points[index];
    if (!point) return "";
    const value = [point.latency_ms !== null && format.latency(point.latency_ms), point.down && t.chart.down].filter(Boolean).join(", ") || t.chart.noData;
    return t.chart.point(format.moment(point.started_at), value);
  };
  const last = points.length - 1;
  const ticks = [points[0]?.started_at, points[Math.floor(points.length / 2)]?.started_at, latency.observed_at].map((value) => format.moment(value ?? ""));
  const point = selected === null ? undefined : points[selected];

  return <>
    <p className="chart-summary">{selected !== null ? describe(selected) : values.length ? t.chart.summary(Math.round(values.reduce((sum, value) => sum + value, 0) / values.length), highest, hasDown) : t.chart.empty}</p>
    <div className="chart">
      <div className="chart-plot">
        <svg viewBox={`0 0 ${points.length} ${height}`} preserveAspectRatio="none" aria-hidden="true">
          <path className="chart-grid" d={`M0 0H${points.length}M0 ${height / 2}H${points.length}M0 ${height}H${points.length}`} />
          {points.map((item, index) => item.down && <rect key={item.started_at} className="chart-down" x={index} y="0" width="1" height={height} />)}
          <path className="chart-line" d={line} />
          {selected !== null && <path className="chart-cursor" d={`M${selected + 0.5} 0V${height}`} />}
        </svg>
        {selected !== null && point && point.latency_ms !== null && <i className="chart-dot" style={{ left: `${((selected + 0.5) / points.length) * 100}%`, top: `${y(point.latency_ms)}%` }} />}
        <input type="range" min={0} max={last} value={selected ?? last} aria-label={t.chart.title} aria-valuetext={describe(selected ?? last)}
          onChange={(event) => setSelected(Number(event.target.value))}
          onFocus={() => setSelected((current) => current ?? last)}
          onBlur={() => setSelected(null)}
          onPointerMove={(event) => {
            const box = event.currentTarget.getBoundingClientRect();
            setSelected(Math.min(last, Math.max(0, Math.floor(((event.clientX - box.left) / box.width) * points.length))));
          }}
          onPointerLeave={() => setSelected(null)} />
      </div>
      <div className="chart-scale" aria-hidden="true"><span>{step * 2} ms</span><span>{step}</span><span>0</span></div>
      <div className="chart-times" aria-hidden="true">{ticks.map((tick, index) => <span key={index}>{tick}</span>)}</div>
    </div>
  </>;
}
