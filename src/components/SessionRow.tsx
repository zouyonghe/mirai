import React from "react";
import { AlertTriangle, Check, CircleDot, Crosshair, GitBranch, HelpCircle, XCircle } from "lucide-react";
import { Messages } from "../i18n";
import { SessionView, WindowRef } from "../types";

interface SessionRowProps {
  session: SessionView;
  nowMs: number;
  hostCandidates: WindowRef[];
  t: Messages;
  onFocus: (sessionKey: string) => void;
  onManualBind: (sessionKey: string, host: WindowRef) => void;
}

function formatAge(nowMs: number, ts: number, nowLabel: string): string {
  if (!ts || nowMs <= ts) return nowLabel;
  const sec = Math.floor((nowMs - ts) / 1000);
  if (sec < 60) return `${sec}s`;
  const min = Math.floor(sec / 60);
  if (min < 60) return `${min}m`;
  const hr = Math.floor(min / 60);
  return `${hr}h`;
}

export const SessionRow: React.FC<SessionRowProps> = ({
  session,
  nowMs,
  hostCandidates,
  t,
  onFocus,
  onManualBind,
}) => {
  const isWaiting = session.display_status === "WaitingApproval";
  const isUncertain = session.display_status === "ApprovalUncertain";
  const isRunning = session.display_status === "Running";
  const isError = session.display_status === "Error";
  const isCompleted = session.display_status === "Completed";

  const borderClass = isWaiting
    ? "border-[#FF9F0A]/45 bg-[#FF9F0A]/[0.08] hover:bg-[#FF9F0A]/[0.13]"
    : isError
      ? "border-[#FF453A]/40 bg-[#FF453A]/[0.07] hover:bg-[#FF453A]/[0.12]"
      : isUncertain
        ? "border-dashed border-[#FF9F0A]/35 bg-white/[0.035] hover:bg-white/[0.065]"
        : "border-white/[0.06] bg-white/[0.03] hover:bg-white/[0.07]";

  const statusIcon = isWaiting ? (
    <AlertTriangle className="w-3.5 h-3.5 text-[#FF9F0A] animate-mirai-pulse shrink-0" />
  ) : isError ? (
    <XCircle className="w-3.5 h-3.5 text-[#FF453A] shrink-0" />
  ) : isUncertain ? (
    <HelpCircle className="w-3.5 h-3.5 text-[#FF9F0A]/80 shrink-0" />
  ) : isRunning ? (
    <CircleDot className="w-3.5 h-3.5 text-[#0A84FF] animate-mirai-pulse shrink-0" />
  ) : isCompleted ? (
    <Check className="w-3.5 h-3.5 text-[#30D158] shrink-0" />
  ) : (
    <span className="w-2 h-2 rounded-full bg-white/30 ml-0.5 mr-1 shrink-0" />
  );

  const firstPending = session.pending_approvals[0];
  const pendingCount = session.pending_approvals.length;

  const subtitle =
    isWaiting && firstPending
      ? t.approvalPrefix(pendingCount, firstPending.summary || firstPending.action)
      : isUncertain
        ? t.approvalUncertain
        : session.flags.needs_resync
          ? t.waitingResync
          : isRunning
            ? session.title || t.working
            : isCompleted
              ? t.completed
              : session.is_placeholder
                ? t.processOnly
                : session.display_status === "Exited"
                  ? t.exited
                  : t.idle;

  const focusLabel =
    session.window_ref.level !== "NONE"
      ? `${session.window_ref.app_name || "Host"} · ${session.window_ref.level}`
      : t.unbound;

  const sourceTag =
    session.source === "server_sse" || session.source === "server_snapshot"
      ? "SSE"
      : session.source === "hook"
        ? "Hook"
        : session.source === "plugin"
          ? "Plugin"
          : "Proc";
  const detachedHost = session.window_ref.level === "NONE" && session.window_ref.app_name;
  const herdrTag = session.herdr ? `Herdr ${session.herdr.address} · ${session.herdr.state || "unknown"}` : null;

  return (
    <div
      onClick={() => session.window_ref.level !== "NONE" && onFocus(session.key)}
      className={`rounded-[12px] border px-2.5 py-2 transition-colors ${borderClass} ${
        session.window_ref.level !== "NONE" ? "cursor-pointer" : "cursor-default"
      }`}
    >
      <div className="flex items-center justify-between gap-2">
        <div className="flex items-center gap-1.5 min-w-0">
          {statusIcon}
          <span className="text-[12px] font-semibold text-white/95 truncate">
            {session.project_name}
          </span>
          {session.git_branch && (
            <span className="inline-flex items-center gap-0.5 text-[10px] text-white/45 bg-white/[0.06] px-1.5 py-0.5 rounded-full truncate max-w-[82px]">
              <GitBranch className="w-2.5 h-2.5 shrink-0" />
              <span className="truncate">{session.git_branch}</span>
            </span>
          )}
        </div>

        <div className="flex items-center gap-1 shrink-0">
          {session.window_ref.level !== "NONE" ? (
            <button
              type="button"
              onClick={(e) => {
                e.stopPropagation();
                onFocus(session.key);
              }}
              className="inline-flex items-center gap-1 text-[10px] font-medium px-2 py-0.5 rounded-full bg-white/[0.10] hover:bg-white/[0.18] text-white/90 transition-colors cursor-pointer"
              title={focusLabel}
            >
              <Crosshair className="w-2.5 h-2.5 text-[#0A84FF]" />
              <span>{focusLabel}</span>
            </button>
          ) : hostCandidates.length > 0 ? (
            <select
              aria-label={t.bindHost}
              defaultValue=""
              onClick={(e) => e.stopPropagation()}
              onChange={(e) => {
                const picked = hostCandidates.find((h) => h.app_name === e.target.value);
                if (picked) onManualBind(session.key, picked);
              }}
              className="text-[10px] bg-white/[0.08] text-white/75 rounded-full px-1.5 py-0.5 border border-white/10 outline-none cursor-pointer"
            >
              <option value="" disabled className="bg-[#1a1c22]">
                {t.bindHost}
              </option>
              {hostCandidates.map((h) => (
                <option key={h.app_name} value={h.app_name || ""} className="bg-[#1a1c22]">
                  {h.app_name}
                </option>
              ))}
            </select>
          ) : (
            <span className="text-[10px] text-white/35 px-1.5 py-0.5 rounded-full bg-white/[0.04]">
              {t.unbound}
            </span>
          )}
        </div>
      </div>

      <div className="flex items-center justify-between gap-2 mt-1 pl-5">
        <span
          className={`text-[11px] truncate ${
            isWaiting ? "text-[#FF9F0A]" : isError ? "text-[#FF453A]" : "text-white/55"
          }`}
        >
          {subtitle}
        </span>
        <span className="text-[10px] text-white/40 shrink-0 max-w-[65%] truncate tabular">
          {session.agent_label} · {herdrTag ? `${herdrTag} · ` : ""}{detachedHost && `${detachedHost} · `}{sourceTag} · {formatAge(nowMs, session.last_state_at, t.now)}
        </span>
      </div>
    </div>
  );
};
