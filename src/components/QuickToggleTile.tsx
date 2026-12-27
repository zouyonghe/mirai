import React from "react";

interface QuickToggleTileProps {
  icon: React.ReactNode;
  label: string;
  active?: boolean;
  onClick: () => void;
}

export const QuickToggleTile: React.FC<QuickToggleTileProps> = ({
  icon,
  label,
  active = false,
  onClick,
}) => {
  return (
    <button
      type="button"
      onClick={onClick}
      className="mirai-tile rounded-[14px] py-2.5 px-1.5 flex flex-col items-center justify-center gap-1.5 hover:bg-white/[0.09] active:scale-[0.97] transition-all cursor-pointer"
    >
      <span
        className={`w-[30px] h-[30px] rounded-full flex items-center justify-center transition-colors ${
          active
            ? "bg-white text-[#0A84FF] shadow-[0_0_12px_rgba(10,132,255,0.35)]"
            : "bg-white/[0.09] text-white/80"
        }`}
      >
        {icon}
      </span>
      <span className="text-[10.5px] font-medium text-white/80 truncate max-w-full">
        {label}
      </span>
    </button>
  );
};
