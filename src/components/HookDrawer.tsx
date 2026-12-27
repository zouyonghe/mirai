import React, { useEffect, useState } from "react";
import { AlertCircle, ArrowLeft, CheckCircle2, RefreshCw, ShieldCheck, Trash2 } from "lucide-react";
import { Messages } from "../i18n";
import { HookDiffPreview, HookInstallStatus } from "../types";

interface HookDrawerProps {
  t: Messages;
  onBack: () => void;
  getStatus: () => Promise<HookInstallStatus>;
  getPreview: () => Promise<HookDiffPreview>;
  onInstall: (expectedHash: string) => Promise<HookInstallStatus>;
  onUninstall: () => Promise<HookInstallStatus>;
}

export const HookDrawer: React.FC<HookDrawerProps> = ({
  t,
  onBack,
  getStatus,
  getPreview,
  onInstall,
  onUninstall,
}) => {
  const [status, setStatus] = useState<HookInstallStatus | null>(null);
  const [preview, setPreview] = useState<HookDiffPreview | null>(null);
  const [previewState, setPreviewState] = useState<"loading" | "ready" | "error">("loading");
  const [msg, setMsg] = useState<string | null>(null);
  const [isErrorMsg, setIsErrorMsg] = useState(false);
  const [busy, setBusy] = useState(false);

  const load = async () => {
    setPreviewState("loading");
    setMsg(null);
    setIsErrorMsg(false);
    try {
      const [s, p] = await Promise.all([getStatus(), getPreview()]);
      setStatus(s);
      setPreview(p);
      setPreviewState("ready");
    } catch (e) {
      setPreview(null);
      setPreviewState("error");
      setIsErrorMsg(true);
      setMsg(String(e));
    }
  };

  useEffect(() => {
    void load();
  }, []);

  // P1-4 & P1-2: Strictly block install unless preview succeeded, hash is non-empty, and mirai-ping exists!
  const canInstall =
    !busy &&
    previewState === "ready" &&
    Boolean(preview?.file_hash) &&
    Boolean(preview?.mirai_ping_ready) &&
    !preview?.already_installed;

  const handleInstall = async () => {
    if (!canInstall || !preview?.file_hash) return;
    setBusy(true);
    setMsg(null);
    setIsErrorMsg(false);
    try {
      const s = await onInstall(preview.file_hash);
      setStatus(s);
      setMsg(t.hooksInstalledOk);
      const p = await getPreview();
      setPreview(p);
      setPreviewState("ready");
    } catch (e) {
      setIsErrorMsg(true);
      setMsg(String(e));
      // Refresh preview on conflict so user gets updated hash
      try {
        const p = await getPreview();
        setPreview(p);
        setPreviewState("ready");
      } catch {
        setPreviewState("error");
      }
    } finally {
      setBusy(false);
    }
  };

  const handleUninstall = async () => {
    setBusy(true);
    setMsg(null);
    setIsErrorMsg(false);
    try {
      const s = await onUninstall();
      setStatus(s);
      setMsg(t.hooksUninstalledOk);
      const p = await getPreview();
      setPreview(p);
      setPreviewState("ready");
    } catch (e) {
      setIsErrorMsg(true);
      setMsg(String(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="mirai-scroll max-h-[570px] overflow-y-auto flex flex-col gap-2.5 [&>*]:shrink-0">
      <div className="flex items-center justify-between">
        <button
          type="button"
          onClick={onBack}
          className="inline-flex items-center gap-1.5 text-[12px] text-white/80 hover:text-white cursor-pointer"
        >
          <ArrowLeft className="w-3.5 h-3.5" />
          <span>{t.syncHooks}</span>
        </button>
        <span className="text-[10.5px] text-white/45">{t.backupAtomicWrite}</span>
      </div>

      <div className="mirai-tile rounded-[16px] p-3 flex flex-col gap-2">
        <div className="flex items-center justify-between">
          <span className="text-[12.5px] font-semibold text-white">OpenCode v2.6+</span>
          <span className="inline-flex items-center gap-1 text-[10.5px] text-[#30D158] bg-[#30D158]/15 px-2 py-0.5 rounded-full">
            <CheckCircle2 className="w-3 h-3" /> {t.zeroConfigSse}
          </span>
        </div>
        <p className="text-[11px] text-white/55 leading-relaxed">{t.opencodeReadOnlyDesc}</p>
      </div>

      <details className="mirai-tile rounded-[16px] p-3">
        <summary className="text-[12.5px] font-semibold text-white cursor-pointer">{t.localAgents}</summary>
        <p className="mt-2 text-[11px] text-white/70 leading-relaxed">{t.localAgentsDesc}</p>
        <code className="mt-1 block text-[10px] text-white/75">pi -e ./integrations/pi/mirai.js</code>
      </details>

      <div className="mirai-tile rounded-[16px] p-3 flex flex-col gap-2.5">
        <div className="flex items-center justify-between">
          <div className="flex items-center gap-1.5">
            <ShieldCheck className="w-4 h-4 text-[#0A84FF]" />
            <span className="text-[12.5px] font-semibold text-white">{t.claudeCodeHooks}</span>
          </div>
          <span
            className={`text-[10.5px] px-2 py-0.5 rounded-full ${
              status?.installed
                ? "text-[#30D158] bg-[#30D158]/15"
                : "text-white/60 bg-white/10"
            }`}
          >
            {status?.installed
              ? t.activeEvents(status.installed_events.length + status.stale_events.length)
              : t.notInstalled}
          </span>
        </div>

        {status && (
          <div className="text-[10.5px] text-white/55 space-y-0.5">
            <div className="truncate">{t.configFile(status.config_path)}</div>
            <div>{t.preservedHooks(status.existing_other_hooks)}</div>
          </div>
        )}

        {previewState === "loading" && (
          <div className="mirai-well rounded-[10px] p-2.5 text-[11px] text-white/55">
            {t.loadingPreview}
          </div>
        )}

        {previewState === "error" && (
          <div className="rounded-[10px] p-2.5 text-[11px] text-[#FF453A] bg-[#FF453A]/10 flex items-center justify-between gap-2">
            <span className="inline-flex items-center gap-1.5">
              <AlertCircle className="w-3.5 h-3.5 shrink-0" />
              <span>{t.previewFailed}</span>
            </span>
            <button
              type="button"
              onClick={() => void load()}
              className="inline-flex items-center gap-1 px-2 py-0.5 rounded-full bg-white/10 text-white text-[10px] cursor-pointer shrink-0"
            >
              <RefreshCw className="w-2.5 h-2.5" />
              {t.retryPreview}
            </button>
          </div>
        )}

        {previewState === "ready" && preview && !preview.mirai_ping_ready && (
          <div className="rounded-[10px] p-2 text-[11px] text-[#FF9F0A] bg-[#FF9F0A]/12">
            {t.pingMissingError}
          </div>
        )}

        {previewState === "ready" && preview && !preview.already_installed && (
          <pre className="mirai-well rounded-[10px] p-2 text-[10px] text-white/75 max-h-[160px] overflow-auto whitespace-pre-wrap break-all leading-relaxed font-mono">
            {preview.preview_snippet}
          </pre>
        )}

        {msg && (
          <div
            className={`text-[11px] rounded-[10px] px-2.5 py-1.5 ${
              isErrorMsg
                ? "text-[#FF453A] bg-[#FF453A]/12"
                : "text-[#32D7EE] bg-[#32D7EE]/10"
            }`}
          >
            {msg}
          </div>
        )}

        <div className="flex items-center gap-2 pt-1">
          <button
            type="button"
            disabled={!canInstall}
            onClick={handleInstall}
            className="flex-1 rounded-full py-1.5 px-3 text-[11.5px] font-medium bg-[#0A84FF] hover:bg-[#0A84FF]/90 disabled:opacity-40 disabled:cursor-not-allowed text-white transition-colors cursor-pointer"
          >
            {preview?.already_installed ? t.alreadySynced : t.backupAndInstall}
          </button>
          {status?.installed && (
            <button
              type="button"
              disabled={busy}
              onClick={handleUninstall}
              className="inline-flex items-center gap-1 rounded-full py-1.5 px-3 text-[11.5px] font-medium bg-[#FF453A]/15 hover:bg-[#FF453A]/25 text-[#FF453A] transition-colors cursor-pointer"
            >
              <Trash2 className="w-3 h-3" />
              {t.uninstall}
            </button>
          )}
        </div>
      </div>
    </div>
  );
};
