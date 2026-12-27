import React from "react";

interface BentoCardProps {
  icon: React.ReactNode;
  iconBg: string;
  title: string;
  metric: string;
  badge?: React.ReactNode;
  children: React.ReactNode;
  footerLeft?: React.ReactNode;
  footerRight?: React.ReactNode;
}

export const BentoCard: React.FC<BentoCardProps> = ({
  icon,
  iconBg,
  title,
  metric,
  badge,
  children,
  footerLeft,
  footerRight,
}) => {
  return (
    <div className="mirai-tile rounded-[16px] p-3 flex flex-col justify-between gap-2">
      <div className="flex items-center gap-2">
        <span
          className="w-[22px] h-[22px] rounded-full flex items-center justify-center text-white shrink-0 shadow-sm"
          style={{ backgroundColor: iconBg }}
        >
          {icon}
        </span>
        <span className="text-[12.5px] font-medium text-white/85 truncate">{title}</span>
      </div>

      <div className="flex items-baseline justify-between gap-1">
        <span className="text-[24px] leading-none font-semibold tracking-tight text-white tabular">
          {metric}
        </span>
        {badge && <div className="text-[11px] font-medium shrink-0">{badge}</div>}
      </div>

      <div>{children}</div>

      {(footerLeft || footerRight) && (
        <div className="flex items-center justify-between gap-1 text-[10.5px] text-white/55 pt-0.5">
          <div className="truncate">{footerLeft}</div>
          <div className="shrink-0">{footerRight}</div>
        </div>
      )}
    </div>
  );
};
