import React from "react";
import { ArrowLeft, Globe } from "lucide-react";
import { LanguageSetting, Messages } from "../i18n";
import { AdapterStatus, UserSettings } from "../types";

interface SettingsDrawerProps {
  t: Messages;
  settings: UserSettings;
  adapters: AdapterStatus[];
  onChange: (next: UserSettings) => void;
  onBack: () => void;
}

export const SettingsDrawer: React.FC<SettingsDrawerProps> = ({
  t,
  settings,
  adapters,
  onChange,
  onBack,
}) => {
  const toggle = (
    key: "auto_watch" | "privacy_hide_project_in_notifications" | "show_active_card" | "show_attention_card"
  ) => {
    onChange({ ...settings, [key]: !settings[key] });
  };

  const setLang = (language: LanguageSetting) => {
    onChange({ ...settings, language });
  };

  const rows: {
    key: "auto_watch" | "privacy_hide_project_in_notifications" | "show_active_card" | "show_attention_card";
    label: string;
    desc: string;
  }[] = [
    {
      key: "auto_watch",
      label: t.settingAutoWatch,
      desc: t.settingAutoWatchDesc,
    },
    {
      key: "privacy_hide_project_in_notifications",
      label: t.settingPrivacy,
      desc: t.settingPrivacyDesc,
    },
    {
      key: "show_active_card",
      label: t.settingShowActive,
      desc: t.settingShowActiveDesc,
    },
    {
      key: "show_attention_card",
      label: t.settingShowAttention,
      desc: t.settingShowAttentionDesc,
    },
  ];

  const langOptions: { value: LanguageSetting; label: string }[] = [
    { value: "auto", label: t.langAuto },
    { value: "zh", label: t.langZh },
    { value: "en", label: t.langEn },
  ];

  return (
    <div className="flex flex-col gap-2.5">
      <div className="flex items-center justify-between">
        <button
          type="button"
          onClick={onBack}
          className="inline-flex items-center gap-1.5 text-[12px] text-white/80 hover:text-white cursor-pointer"
        >
          <ArrowLeft className="w-3.5 h-3.5" />
          <span>{t.settings}</span>
        </button>
        <span className="text-[10.5px] text-white/45">{t.shortcutHint}</span>
      </div>

      {/* Language selector */}
      <div className="mirai-tile rounded-[16px] p-3 flex items-center justify-between gap-2">
        <div className="inline-flex items-center gap-2 text-[12px] font-medium text-white/90">
          <Globe className="w-3.5 h-3.5 text-[#0A84FF]" />
          <span>{t.language}</span>
        </div>
        <div className="mirai-well rounded-full p-0.5 flex items-center gap-0.5">
          {langOptions.map((opt) => (
            <button
              key={opt.value}
              type="button"
              onClick={() => setLang(opt.value)}
              className={`px-2.5 py-0.5 rounded-full text-[11px] font-medium transition-colors cursor-pointer ${
                settings.language === opt.value
                  ? "bg-[#0A84FF] text-white"
                  : "text-white/60 hover:text-white"
              }`}
            >
              {opt.label}
            </button>
          ))}
        </div>
      </div>

      <div className="mirai-tile rounded-[16px] p-3 flex flex-col gap-2.5">
        {rows.map((r) => (
          <div key={r.key} className="flex items-center justify-between gap-3">
            <div className="min-w-0">
              <div className="text-[12px] font-medium text-white/90">{r.label}</div>
              <div className="text-[10.5px] text-white/45">{r.desc}</div>
            </div>
            <button
              type="button"
              onClick={() => toggle(r.key)}
              className={`w-9 h-5 rounded-full p-0.5 transition-colors shrink-0 cursor-pointer ${
                settings[r.key] ? "bg-[#0A84FF]" : "bg-white/15"
              }`}
            >
              <span
                className={`block w-4 h-4 rounded-full bg-white transition-transform ${
                  settings[r.key] ? "translate-x-4" : "translate-x-0"
                }`}
              />
            </button>
          </div>
        ))}
      </div>

      <div className="mirai-tile rounded-[16px] p-3 flex flex-col gap-1.5">
        <div className="text-[11px] font-semibold uppercase tracking-wider text-white/45">
          {t.adapterHealth}
        </div>
        {adapters.map((a) => (
          <div key={a.agent_type} className="flex items-center justify-between text-[11px]">
            <span className="text-white/80">{a.agent_type}</span>
            <span className="text-white/55 truncate max-w-[190px]">
              {a.health} {a.detail ? `· ${a.detail}` : ""}
            </span>
          </div>
        ))}
      </div>
    </div>
  );
};
