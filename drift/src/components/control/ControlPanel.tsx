import { useEffect, useState } from "react";
import { useAuthPanel } from "../../hooks/control/useAuthPanel";
import { useControlConfig } from "../../hooks/control/useControlConfig";
import { useDiagnosticsPanel } from "../../hooks/control/useDiagnosticsPanel";
import { useFilterRuntimeStatus } from "../../hooks/control/useFilterRuntimeStatus";
import { useRoomConnections } from "../../hooks/control/useRoomConnections";
import { useShortcutSettings } from "../../hooks/control/useShortcutSettings";
import { useThemePreference } from "../../hooks/control/useThemePreference";
import { useVerticalFlowStatus } from "../../hooks/control/useVerticalFlowStatus";
import { useRoomSessions } from "../../hooks/useRoomSessions";
import type { AppConfig } from "../../types/config";
import { AccountSettings } from "./AccountSettings";
import { ControlShell } from "./ControlShell";
import { DiagnosticsSettings } from "./DiagnosticsSettings";
import { DisplaySettings } from "./DisplaySettings";
import { FilterSettings } from "./FilterSettings";
import { LiveMonitorSettings } from "./LiveMonitorSettings";
import { RoomConnectionStatus } from "./RoomSettings";
import type { SettingsTab } from "./settingsNavigation";
import { ShortcutSettings } from "./ShortcutSettings";

type ControlPanelProps = {
  configReady?: boolean;
  config: AppConfig;
  onConfigChange: (config: AppConfig) => void;
};

export function ControlPanel({
  configReady,
  config,
  onConfigChange,
}: ControlPanelProps) {
  const [draftRoomId, setDraftRoomId] = useState(config.roomId);
  const [activeTab, setActiveTab] = useState<SettingsTab>("room");
  const [isSidebarCollapsed, setIsSidebarCollapsed] = useState(false);
  const [displayConfigError, setDisplayConfigError] = useState<string | null>(
    null,
  );
  const filterRuntimeStatus = useFilterRuntimeStatus();
  const verticalFlowStatus = useVerticalFlowStatus();
  const { sessions, snapshotError } = useRoomSessions({ enabled: true });

  const {
    resetAppearance,
    saveConfig,
    saveFilterRules,
    updateAppearance,
    updateMessageDisplay,
  } = useControlConfig({ config, onConfigChange, configReady });
  const themePreference = useThemePreference({
    theme: config.appearance.theme,
    saveTheme: (theme) => updateAppearance({ theme }),
  });
  const {
    authError,
    authStatus,
    isAuthBusy,
    isQrPolling,
    logoutAuth,
    qrPollResult,
    qrSession,
    startQrLogin,
    validateAuthSession,
  } = useAuthPanel();
  const roomConnections = useRoomConnections({ config, saveConfig, sessions });
  const {
    draftOverlayShortcut,
    draftSendShortcut,
    draftShortcut,
    resetOverlayShortcut,
    resetSendShortcut,
    resetShortcut,
    saveOverlayShortcut,
    saveSendShortcut,
    saveShortcut,
    setDraftOverlayShortcut,
    setDraftSendShortcut,
    setDraftShortcut,
    shortcutError,
  } = useShortcutSettings({ config, saveConfig });
  const {
    apiTestError,
    apiTestSteps,
    expandedApiStepKey,
    isApiTesting,
    setExpandedApiStepKey,
    testApi,
  } = useDiagnosticsPanel(draftRoomId);

  useEffect(() => {
    setDraftRoomId(config.roomId);
  }, [config.roomId]);

  async function persistDisplayConfig(save: () => Promise<void>) {
    try {
      await save();
      setDisplayConfigError(null);
    } catch {
      setDisplayConfigError("显示设置保存失败，已保留原设置");
    }
  }

  async function updateDisplayAppearance(
    appearance: Parameters<typeof updateAppearance>[0],
  ) {
    await persistDisplayConfig(() => updateAppearance(appearance));
  }

  async function updateDisplayMessageConfig(
    messageDisplay: Parameters<typeof updateMessageDisplay>[0],
  ) {
    await persistDisplayConfig(() => updateMessageDisplay(messageDisplay));
  }

  async function resetDisplayAppearance() {
    await persistDisplayConfig(resetAppearance);
  }

  const roomLabels = new Map<number, string>();
  for (const session of sessions) {
    const roomId = session.roomId ?? session.requestedRoomId;
    const anchorName = session.anchorName?.trim();
    roomLabels.set(
      roomId,
      anchorName && anchorName !== "未知"
        ? `${anchorName} · ${roomId}`
        : `房间 ${roomId}`,
    );
  }

  return (
    <ControlShell
      activeTab={activeTab}
      collapsed={isSidebarCollapsed}
      footer={
        <span>
          {config.shortcuts.toggleEditMode} 切换编辑模式 ·{" "}
          {config.shortcuts.toggleOverlayWindow} 显示/隐藏弹幕窗口 ·{" "}
          {config.shortcuts.openSendDanmaku} 发送弹幕
        </span>
      }
      isThemeSaving={themePreference.isThemeSaving}
      onCollapsedChange={setIsSidebarCollapsed}
      onTabChange={setActiveTab}
      onThemeToggle={themePreference.toggleTheme}
      status={
        <RoomConnectionStatus
          sessions={sessions}
          onDisconnectAllRooms={activeTab === "room" ? roomConnections.disconnectAllRooms : undefined}
        />
      }
      theme={themePreference.theme}
      themeError={themePreference.themeError}
    >
        {activeTab === "room" ? (
          <LiveMonitorSettings
            commandErrors={roomConnections.commandErrors}
            draftRoomId={draftRoomId}
            legacySavedRooms={config.savedRooms}
            onConnectBilibiliRoom={(roomId) =>
              roomConnections.connectDraftRoom(roomId)
            }
            onConnectDraftRoom={() =>
              roomConnections.connectDraftRoom(draftRoomId)
            }
            onDisconnectAllRooms={roomConnections.disconnectAllRooms}
            onDisconnectSession={roomConnections.disconnectSession}
            onRetrySession={roomConnections.retrySession}
            onRoomIdChange={setDraftRoomId}
            sessions={sessions}
            snapshotError={snapshotError}
          />
        ) : null}

        {activeTab === "display" ? (
          <DisplaySettings
            appearance={config.appearance}
            displayConfigError={displayConfigError}
            messageDisplay={config.messageDisplay}
            onResetAppearance={resetDisplayAppearance}
            onUpdateAppearance={updateDisplayAppearance}
            onUpdateMessageDisplay={updateDisplayMessageConfig}
            verticalFlowStatus={verticalFlowStatus}
          />
        ) : null}

        {activeTab === "account" ? (
          <AccountSettings
            authError={authError}
            authStatus={authStatus}
            isAuthBusy={isAuthBusy}
            isPolling={isQrPolling}
            onLogout={logoutAuth}
            onStartLogin={startQrLogin}
            onValidateSession={validateAuthSession}
            pollResult={qrPollResult}
            qrSession={qrSession}
          />
        ) : null}

        {activeTab === "filter" ? (
          <FilterSettings
            blockedWords={config.filter.blockedWords}
            onRulesChange={saveFilterRules}
            roomLabels={roomLabels}
            rules={config.filter.rules}
            runtimeStatus={filterRuntimeStatus}
          />
        ) : null}

        {activeTab === "shortcuts" ? (
          <ShortcutSettings
            draftShortcut={draftShortcut}
            draftOverlayShortcut={draftOverlayShortcut}
            draftSendShortcut={draftSendShortcut}
            onOverlayShortcutChange={setDraftOverlayShortcut}
            onResetShortcut={resetShortcut}
            onResetOverlayShortcut={resetOverlayShortcut}
            onResetSendShortcut={resetSendShortcut}
            onSaveShortcut={saveShortcut}
            onSaveOverlayShortcut={saveOverlayShortcut}
            onSaveSendShortcut={saveSendShortcut}
            onSendShortcutChange={setDraftSendShortcut}
            onShortcutChange={setDraftShortcut}
            shortcutError={shortcutError}
          />
        ) : null}

        {activeTab === "diagnostics" ? (
          <DiagnosticsSettings
            apiTestError={apiTestError}
            apiTestSteps={apiTestSteps}
            draftRoomId={draftRoomId}
            expandedApiStepKey={expandedApiStepKey}
            isApiTesting={isApiTesting}
            mockPanelEnabled={config.mockPanelEnabled}
            onExpandedApiStepChange={setExpandedApiStepKey}
            onMockPanelToggle={(enabled) =>
              saveConfig((current) => ({
                ...current,
                mockPanelEnabled: enabled,
              }))
            }
            onTestApi={testApi}
          />
        ) : null}
    </ControlShell>
  );
}
