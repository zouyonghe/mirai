import React from "react";
import { ActivityPoint } from "../types";

interface SparklineProps {
  points: ActivityPoint[];
}

export const Sparkline: React.FC<SparklineProps> = ({ points }) => {
  const w = 148;
  const h = 36;
  const padY = 4;

  // Ensure at least 2 points for smooth SVG path
  const data =
    points.length >= 2
      ? points.slice(-30)
      : [
          { ts: 0, running: points[0]?.running ?? 0, waiting: points[0]?.waiting ?? 0 },
          { ts: 1, running: points[0]?.running ?? 0, waiting: points[0]?.waiting ?? 0 },
        ];

  const maxVal = Math.max(
    3,
    ...data.map((p) => p.running + p.waiting)
  );

  const toPath = (values: number[]) =>
    values
      .map((v, i) => {
        const x = (i / (values.length - 1)) * w;
        const y = h - padY - (v / maxVal) * (h - padY * 2);
        return `${i === 0 ? "M" : "L"}${x.toFixed(1)},${y.toFixed(1)}`;
      })
      .join(" ");

  const runVals = data.map((p) => p.running);
  const totalVals = data.map((p) => p.running + p.waiting);

  const runLine = toPath(runVals);
  const runArea = `${runLine} L${w},${h} L0,${h} Z`;
  const waitLine = toPath(totalVals);

  return (
    <div className="mirai-well rounded-[10px] px-1.5 py-1 overflow-hidden">
      <svg viewBox={`0 0 ${w} ${h}`} className="w-full h-[36px] block">
        <defs>
          <linearGradient id="miraiBlueFill" x1="0" y1="0" x2="0" y2="1">
            <stop offset="0%" stopColor="#0A84FF" stopOpacity="0.40" />
            <stop offset="100%" stopColor="#0A84FF" stopOpacity="0.02" />
          </linearGradient>
        </defs>
        <path d={runArea} fill="url(#miraiBlueFill)" />
        {data.some((p) => p.waiting > 0) && (
          <path
            d={waitLine}
            fill="none"
            stroke="#FF9F0A"
            strokeWidth="1.5"
            strokeLinecap="round"
            strokeLinejoin="round"
            opacity="0.9"
          />
        )}
        <path
          d={runLine}
          fill="none"
          stroke="#0A84FF"
          strokeWidth="1.8"
          strokeLinecap="round"
          strokeLinejoin="round"
        />
      </svg>
    </div>
  );
};
