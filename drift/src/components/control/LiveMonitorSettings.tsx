import { useCallback, useEffect, useMemo, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import {
  Bell,
  Download,
  Plus,
  Radio,
  RefreshCw,
  Search,
  SlidersHorizontal,
  Star,
  Trash2,
} from "lucide-react";
import type { SavedRoom } from "../../types/config";
import type { RoomSessionSnapshot } from "../../types/roomSession";
import { Button, IconButton, Input } from "../ui";
import { RoomSessionList } from "./RoomSessionList";
import { StatusBanner } from "./settings-ui";

export type MonitorPlatform = "bilibili" | "douyu" | "douyin";

export type MonitorSettingsData = {
  pollInterval: number;
  notifyEnabled: boolean;
  ignoreLoop: boolean;
  notifyOnStartup: boolean;
};

export type MonitorStreamerView = {
  id: string;
  platform: MonitorPlatform | string;
  roomId: string;
  alias: string;
  notify: boolean; // true = 特别关注（开播弹桌面通知）
  status: "live" | "loop" | "offline" | "loading" | "error" | string;
  title: string;
  anchorName: string;
  avatar: string;
  cover: string;
  area: string;
  viewers: string;
  roomUrl: string;
  liveSince: string;
  errorMsg: string;
  checkedAt: number;
};

export type MonitorEventItem = {
  time: string;
  title: string;
  message: string;
  url: string;
  notified: boolean;
  detail: string;
};

export type MonitorSnapshot = {
  settings: MonitorSettingsData;
  streamers: MonitorStreamerView[];
  isRefreshing: boolean;
  lastRefreshAt: number;
  nextRefreshAt: number;
  events: MonitorEventItem[];
  serverTime: number;
};

type LiveMonitorSettingsProps = {
  commandErrors: Record<string, string>;
  draftRoomId: string;
  legacySavedRooms: SavedRoom[];
  onConnectBilibiliRoom: (roomId: string) => void | Promise<void>;
  onConnectDraftRoom: () => void | Promise<void>;
  onDisconnectAllRooms: () => void | Promise<void>;
  onDisconnectSession: (sessionId: string) => void | Promise<void>;
  onRetrySession: (session: RoomSessionSnapshot) => void | Promise<void>;
  onRoomIdChange: (roomId: string) => void;
  sessions: RoomSessionSnapshot[];
  snapshotError: string;
};

const PLATFORM_META: Record<string, { label: string; badgeClass: string }> = {
  bilibili: {
    label: "B站",
    badgeClass: "border-[#fb7299]/50 text-[#fb7299] bg-[#fb7299]/10",
  },
  douyu: {
    label: "斗鱼",
    badgeClass: "border-[#ff6d00]/50 text-[#ff8a33] bg-[#ff6d00]/10",
  },
  douyin: {
    label: "抖音",
    badgeClass: "border-[#00e5d4]/50 text-[#00d1c1] bg-[#00e5d4]/10",
  },
};

const STATUS_META: Record<string, { label: string; cls: string }> = {
  live: { label: "LIVE 直播中", cls: "bg-[#ff4757] text-white" },
  loop: { label: "轮播中", cls: "bg-[#f59e0b] text-black" },
  offline: { label: "未开播", cls: "bg-black/70 text-white/80" },
  loading: { label: "检查中", cls: "bg-black/70 text-white/80" },
  error: { label: "异常", cls: "bg-red-900/80 text-red-200" },
};

export function LiveMonitorSettings({
  commandErrors,
  draftRoomId,
  legacySavedRooms,
  onConnectBilibiliRoom,
  onConnectDraftRoom,
  onDisconnectAllRooms,
  onDisconnectSession,
  onRetrySession,
  onRoomIdChange,
  sessions,
  snapshotError,
}: LiveMonitorSettingsProps) {
  const [snapshot, setSnapshot] = useState<MonitorSnapshot | null>(null);
  const [platformFilter, setPlatformFilter] = useState<string>("all");
  const [onlyLive, setOnlyLive] = useState(false);
  const [onlySpecial, setOnlySpecial] = useState(false);
  const [searchQuery, setSearchQuery] = useState("");
  const [showSettings, setShowSettings] = useState(false);

  // 添加主播表单
  const [addInput, setAddInput] = useState("");
  const [addPlatform, setAddPlatform] = useState("");
  const [addAlias, setAddAlias] = useState("");
  const [addSpecial, setAddSpecial] = useState(true);
  const [isAdding, setIsAdding] = useState(false);
  const [isSyncingLegacy, setIsSyncingLegacy] = useState(false);

  // 提示消息
  const [feedback, setFeedback] = useState<{
    type: "ok" | "err";
    text: string;
  } | null>(null);

  const [countdown, setCountdown] = useState<string>("--");

  const showNotice = useCallback((type: "ok" | "err", text: string) => {
    setFeedback({ type, text });
  }, []);

  useEffect(() => {
    if (!feedback) return;
    const timer = window.setTimeout(() => setFeedback(null), 3200);
    return () => window.clearTimeout(timer);
  }, [feedback]);

  const loadSnapshot = useCallback(async () => {
    try {
      const data = await invoke<MonitorSnapshot>("live_monitor_get_snapshot");
      setSnapshot(data);
    } catch {
      // 忽略测试环境或初始化瞬间错误
    }
  }, []);

  useEffect(() => {
    void loadSnapshot();
    let unlisten: (() => void) | null = null;
    void listen("live-monitor:updated", () => {
      void loadSnapshot();
    }).then((fn) => {
      unlisten = fn;
    });
    return () => {
      if (unlisten) unlisten();
    };
  }, [loadSnapshot]);

  useEffect(() => {
    const tick = () => {
      if (!snapshot) {
        setCountdown("--");
        return;
      }
      if (snapshot.isRefreshing) {
        setCountdown("刷新中");
        return;
      }
      if (!snapshot.nextRefreshAt) {
        setCountdown("--");
        return;
      }
      const left = Math.max(
        0,
        Math.round(snapshot.nextRefreshAt - Date.now() / 1000),
      );
      setCountdown(`${left}s`);
    };
    tick();
    const id = window.setInterval(tick, 1000);
    return () => window.clearInterval(id);
  }, [snapshot]);

  // 映射已连接的 B站房间号 -> sessionId，支持一键连接或一键断开
  const sessionByBiliRoomId = useMemo(() => {
    const map = new Map<string, RoomSessionSnapshot>();
    for (const s of sessions) {
      map.set(String(s.requestedRoomId), s);
      if (s.roomId != null) {
        map.set(String(s.roomId), s);
      }
    }
    return map;
  }, [sessions]);

  // 计算原 Drift 收藏里尚未进入统一列表的 B站房间
  const unimportedLegacyRooms = useMemo(() => {
    const existingBiliIds = new Set(
      (snapshot?.streamers ?? [])
        .filter((s) => s.platform === "bilibili")
        .map((s) => String(s.roomId)),
    );
    return legacySavedRooms.filter(
      (r) => r.roomId && !existingBiliIds.has(String(r.roomId)),
    );
  }, [legacySavedRooms, snapshot]);

  const filteredStreamers = useMemo(() => {
    const list = snapshot?.streamers ?? [];
    const q = searchQuery.trim().toLowerCase();
    return list.filter((item) => {
      if (platformFilter !== "all" && item.platform !== platformFilter) {
        return false;
      }
      if (onlyLive && item.status !== "live") {
        return false;
      }
      if (onlySpecial && !item.notify) {
        return false;
      }
      if (q) {
        const hay =
          `${item.alias} ${item.anchorName} ${item.title} ${item.roomId} ${item.area}`.toLowerCase();
        if (!hay.includes(q)) return false;
      }
      return true;
    });
  }, [snapshot, platformFilter, onlyLive, onlySpecial, searchQuery]);

  const liveCount = useMemo(
    () => (snapshot?.streamers ?? []).filter((s) => s.status === "live").length,
    [snapshot],
  );
  const specialCount = useMemo(
    () => (snapshot?.streamers ?? []).filter((s) => s.notify).length,
    [snapshot],
  );
  const totalCount = snapshot?.streamers.length ?? 0;

  async function handleRefresh() {
    try {
      const data = await invoke<MonitorSnapshot>("live_monitor_refresh");
      setSnapshot(data);
      showNotice("ok", "已同步三平台最新开播状态");
    } catch (err) {
      showNotice("err", `刷新失败: ${String(err)}`);
    }
  }

  async function handleTestNotify() {
    try {
      const msg = await invoke<string>("live_monitor_test_notify");
      showNotice("ok", msg || "已发送测试桌面通知");
    } catch (err) {
      showNotice("err", `通知测试失败: ${String(err)}`);
    }
  }

  async function handleAddStreamer(e: React.FormEvent) {
    e.preventDefault();
    if (!addInput.trim()) {
      showNotice("err", "请先粘贴直播间链接或输入房间号");
      return;
    }
    setIsAdding(true);
    try {
      const data = await invoke<MonitorSnapshot>("live_monitor_add_streamer", {
        input: addInput.trim(),
        platform: addPlatform || null,
        alias: addAlias.trim() || null,
        notify: addSpecial,
      });
      setSnapshot(data);
      setAddInput("");
      setAddAlias("");
      showNotice(
        "ok",
        addSpecial ? "已添加并设为「特别关注」" : "已添加到关注列表",
      );
    } catch (err) {
      showNotice("err", String(err));
    } finally {
      setIsAdding(false);
    }
  }

  async function handleSyncLegacyRooms() {
    if (unimportedLegacyRooms.length === 0) return;
    setIsSyncingLegacy(true);
    try {
      const rooms = unimportedLegacyRooms.map((r) => ({
        roomId: String(r.roomId),
        alias: r.displayName || r.anchorName || "",
      }));
      const data = await invoke<MonitorSnapshot>(
        "live_monitor_sync_bilibili_rooms",
        { rooms },
      );
      setSnapshot(data);
      showNotice(
        "ok",
        `已同步 ${rooms.length} 个原 B站收藏（默认普通关注，可按需点亮 ⭐ 特别关注）`,
      );
    } catch (err) {
      showNotice("err", `同步失败: ${String(err)}`);
    } finally {
      setIsSyncingLegacy(false);
    }
  }

  async function handleToggleSpecial(item: MonitorStreamerView) {
    try {
      const nextVal = !item.notify;
      const data = await invoke<MonitorSnapshot>(
        "live_monitor_update_streamer",
        {
          id: item.id,
          notify: nextVal,
        },
      );
      setSnapshot(data);
      showNotice(
        "ok",
        nextVal
          ? `已将「${item.alias || item.anchorName || item.roomId}」设为特别关注（开播弹窗提醒）`
          : `已取消特别关注（保留在列表中，不再弹窗）`,
      );
    } catch (err) {
      showNotice("err", String(err));
    }
  }

  async function handleDelete(item: MonitorStreamerView) {
    try {
      const data = await invoke<MonitorSnapshot>(
        "live_monitor_delete_streamer",
        { id: item.id },
      );
      setSnapshot(data);
      showNotice("ok", `已移除 ${item.alias || item.anchorName || item.roomId}`);
    } catch (err) {
      showNotice("err", String(err));
    }
  }

  async function handleUpdateSettings(patch: Partial<MonitorSettingsData>) {
    try {
      const data = await invoke<MonitorSnapshot>(
        "live_monitor_update_settings",
        {
          pollInterval: patch.pollInterval,
          notifyEnabled: patch.notifyEnabled,
          ignoreLoop: patch.ignoreLoop,
          notifyOnStartup: patch.notifyOnStartup,
        },
      );
      setSnapshot(data);
      showNotice("ok", "监控设置已保存");
    } catch (err) {
      showNotice("err", String(err));
    }
  }

  async function handleOpenUrl(url: string) {
    if (!url) return;
    try {
      await invoke("live_monitor_open_url", { url });
    } catch (err) {
      showNotice("err", String(err));
    }
  }

  return (
    <div className="h-full overflow-y-auto px-4 py-3 text-drift-ink">
      <div className="mx-auto flex max-w-5xl flex-col gap-3">
        {/* 区块一：B站悬浮弹幕直连与当前活跃会话 */}
        <section className="rounded-lg border border-drift-line bg-[var(--drift-ui-workspace)]">
          <div className="flex flex-wrap items-center justify-between gap-2 border-b border-drift-line px-3 py-2">
            <div>
              <div className="text-xs font-semibold">悬浮弹幕连接（B站）</div>
              <div className="text-[10px] text-[var(--drift-ui-muted)]">
                {sessions.length === 0
                  ? "未连接任何弹幕会话 · 可输入房间号直连，或在下方 B站卡片点「接入弹幕」"
                  : `当前已连接 ${sessions.length} 路弹幕会话（最多支持 5 路合流）`}
              </div>
            </div>
            <div className="flex items-center gap-1.5">
              <div className="flex items-center gap-1">
                <Input
                  id="control-room-id"
                  inputMode="numeric"
                  onChange={(e) => onRoomIdChange(e.currentTarget.value)}
                  onKeyDown={(e) => {
                    if (e.key === "Enter" && draftRoomId.trim()) {
                      void onConnectDraftRoom();
                    }
                  }}
                  placeholder="快速输入 B站房间号"
                  value={draftRoomId}
                  className="w-36"
                />
                <IconButton
                  aria-label="如何获取房间号"
                  onClick={() => invoke("open_help_window")}
                  size="sm"
                  title="如何获取房间号"
                  variant="ghost"
                >
                  ?
                </IconButton>
                <Button
                  disabled={!draftRoomId.trim()}
                  onClick={() => void onConnectDraftRoom()}
                  size="sm"
                  variant="primary"
                >
                  连接弹幕
                </Button>
              </div>
              {sessions.length > 0 ? (
                <Button
                  onClick={() => void onDisconnectAllRooms()}
                  size="sm"
                  variant="danger"
                >
                  全部断开
                </Button>
              ) : null}
            </div>
          </div>

          {snapshotError || commandErrors.draft || commandErrors.all ? (
            <div className="grid gap-2 border-b border-drift-line p-2.5">
              {snapshotError ? (
                <StatusBanner
                  description={snapshotError}
                  title="房间会话状态不可用"
                  tone="danger"
                />
              ) : null}
              {commandErrors.draft ? (
                <StatusBanner
                  description={commandErrors.draft}
                  title="连接失败"
                  tone="danger"
                />
              ) : null}
              {commandErrors.all ? (
                <StatusBanner
                  description={commandErrors.all}
                  title="操作失败"
                  tone="danger"
                />
              ) : null}
            </div>
          ) : null}

          {sessions.length > 0 ? (
            <div className="p-2.5">
              <RoomSessionList
                avatarUrls={{}}
                commandErrors={commandErrors}
                details={{}}
                onDisconnectSession={(sessionId) =>
                  void onDisconnectSession(sessionId)
                }
                onRetrySession={(session) => void onRetrySession(session)}
                onSaveRoom={async (session) => {
                  const rid = String(session.roomId ?? session.requestedRoomId);
                  try {
                    const data = await invoke<MonitorSnapshot>(
                      "live_monitor_add_streamer",
                      {
                        input: rid,
                        platform: "bilibili",
                        alias: session.anchorName?.trim() || null,
                        notify: false,
                      },
                    );
                    setSnapshot(data);
                    showNotice("ok", `已将房间 ${rid} 加入关注列表`);
                  } catch (err) {
                    showNotice("err", String(err));
                  }
                }}
                sessions={sessions}
              />
            </div>
          ) : null}
        </section>

        {/* 区块二：三平台关注与特别关注开播监控 */}
        <div className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-drift-line bg-[var(--drift-ui-workspace)] p-3">
          <div className="flex flex-wrap items-center gap-4">
            <div>
              <div className="text-[10px] text-[var(--drift-ui-muted)]">正在直播</div>
              <div className="text-lg font-bold text-[#ff4757]">{liveCount}</div>
            </div>
            <div>
              <div className="text-[10px] text-[var(--drift-ui-muted)]">⭐ 特别关注</div>
              <div className="text-lg font-bold text-amber-400">{specialCount}</div>
            </div>
            <div>
              <div className="text-[10px] text-[var(--drift-ui-muted)]">关注总数</div>
              <div className="text-lg font-bold">{totalCount}</div>
            </div>
            <div>
              <div className="text-[10px] text-[var(--drift-ui-muted)]">下次检查</div>
              <div className="font-mono text-sm font-semibold">{countdown}</div>
            </div>
          </div>

          <div className="flex flex-wrap items-center gap-2">
            {unimportedLegacyRooms.length > 0 ? (
              <button
                type="button"
                disabled={isSyncingLegacy}
                onClick={() => void handleSyncLegacyRooms()}
                className="inline-flex items-center gap-1 rounded-md border border-blue-500/40 bg-blue-500/15 px-2.5 py-1.5 text-xs font-medium text-blue-300 hover:bg-blue-500/25 disabled:opacity-50"
              >
                <Download size={13} />
                {isSyncingLegacy
                  ? "同步中..."
                  : `同步原 B站收藏 (${unimportedLegacyRooms.length})`}
              </button>
            ) : null}
            <button
              type="button"
              disabled={snapshot?.isRefreshing}
              onClick={() => void handleRefresh()}
              className="inline-flex items-center gap-1.5 rounded-md border border-drift-line bg-drift-surface-dark px-2.5 py-1.5 text-xs font-medium hover:opacity-90 disabled:opacity-50"
            >
              <RefreshCw
                size={13}
                className={snapshot?.isRefreshing ? "animate-spin" : ""}
              />
              {snapshot?.isRefreshing ? "刷新中" : "立即刷新"}
            </button>
            <button
              type="button"
              onClick={() => void handleTestNotify()}
              className="inline-flex items-center gap-1.5 rounded-md border border-drift-line bg-drift-surface-dark px-2.5 py-1.5 text-xs font-medium hover:opacity-90"
            >
              <Bell size={13} />
              测试通知
            </button>
            <button
              type="button"
              onClick={() => setShowSettings((v) => !v)}
              className="inline-flex items-center gap-1.5 rounded-md border border-drift-line bg-drift-surface-dark px-2.5 py-1.5 text-xs font-medium hover:opacity-90"
            >
              <SlidersHorizontal size={13} />
              监控设置
            </button>
          </div>
        </div>

        {/* 提示反馈条 */}
        {feedback ? (
          <div
            className={`rounded-md border px-3 py-1.5 text-xs ${
              feedback.type === "err"
                ? "border-red-500/40 bg-red-500/10 text-red-400"
                : "border-emerald-500/40 bg-emerald-500/10 text-emerald-400"
            }`}
          >
            {feedback.text}
          </div>
        ) : null}

        {/* 监控设置折叠面板 */}
        {showSettings && snapshot ? (
          <div className="grid grid-cols-1 gap-3 rounded-lg border border-drift-line bg-[var(--drift-ui-workspace)] p-3 text-xs sm:grid-cols-3">
            <label className="flex flex-col gap-1">
              <span className="text-[var(--drift-ui-muted)]">轮询间隔（秒，15~600）</span>
              <input
                type="number"
                min={15}
                max={600}
                defaultValue={snapshot.settings.pollInterval}
                onBlur={(e) => {
                  const val = Number(e.target.value);
                  if (Number.isFinite(val) && val >= 15) {
                    void handleUpdateSettings({ pollInterval: Math.round(val) });
                  }
                }}
                className="rounded-md border border-drift-line bg-drift-surface-dark px-2.5 py-1.5 text-xs text-drift-ink outline-none"
              />
            </label>
            <label className="flex cursor-pointer items-center justify-between rounded-md border border-drift-line bg-drift-surface-dark px-3 py-2">
              <span>特别关注开播弹桌面通知</span>
              <input
                type="checkbox"
                checked={snapshot.settings.notifyEnabled}
                onChange={(e) =>
                  void handleUpdateSettings({ notifyEnabled: e.target.checked })
                }
              />
            </label>
            <label className="flex cursor-pointer items-center justify-between rounded-md border border-drift-line bg-drift-surface-dark px-3 py-2">
              <span>忽略轮播 / 放录像</span>
              <input
                type="checkbox"
                checked={snapshot.settings.ignoreLoop}
                onChange={(e) =>
                  void handleUpdateSettings({ ignoreLoop: e.target.checked })
                }
              />
            </label>
          </div>
        ) : null}

        {/* 快捷添加主播表单 */}
        <form
          onSubmit={(e) => void handleAddStreamer(e)}
          className="flex flex-wrap items-center gap-2 rounded-lg border border-drift-line bg-[var(--drift-ui-workspace)] p-2.5"
        >
          <input
            type="text"
            value={addInput}
            onChange={(e) => setAddInput(e.target.value)}
            placeholder="粘贴 B站 / 斗鱼 / 抖音 直播间链接，或输入房间号..."
            className="min-w-[200px] flex-1 rounded-md border border-drift-line bg-drift-surface-dark px-2.5 py-1.5 text-xs text-drift-ink outline-none focus:border-blue-500"
          />
          <select
            value={addPlatform}
            onChange={(e) => setAddPlatform(e.target.value)}
            className="rounded-md border border-drift-line bg-drift-surface-dark px-2 py-1.5 text-xs text-drift-ink outline-none"
          >
            <option value="">自动识别平台</option>
            <option value="bilibili">B站</option>
            <option value="douyu">斗鱼</option>
            <option value="douyin">抖音</option>
          </select>
          <input
            type="text"
            value={addAlias}
            onChange={(e) => setAddAlias(e.target.value)}
            placeholder="备注名（可选）"
            className="w-28 rounded-md border border-drift-line bg-drift-surface-dark px-2.5 py-1.5 text-xs text-drift-ink outline-none"
          />
          <label
            title="开启后，该主播真开播时会自动弹出 Windows 桌面通知"
            className="inline-flex cursor-pointer items-center gap-1 rounded-md border border-drift-line bg-drift-surface-dark px-2 py-1.5 text-xs text-drift-ink"
          >
            <input
              type="checkbox"
              checked={addSpecial}
              onChange={(e) => setAddSpecial(e.target.checked)}
            />
            <Star
              size={12}
              className={
                addSpecial
                  ? "fill-amber-400 text-amber-400"
                  : "text-[var(--drift-ui-muted)]"
              }
            />
            <span>特别关注</span>
          </label>
          <button
            type="submit"
            disabled={isAdding}
            className="inline-flex items-center gap-1 rounded-md bg-blue-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-blue-500 disabled:opacity-50"
          >
            <Plus size={13} />
            {isAdding ? "抓取中..." : "添加"}
          </button>
        </form>

        {/* 筛选与搜索栏 */}
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="flex flex-wrap items-center gap-1.5">
            {[
              { id: "all", label: "全部" },
              { id: "bilibili", label: "B站" },
              { id: "douyu", label: "斗鱼" },
              { id: "douyin", label: "抖音" },
            ].map((tab) => (
              <button
                key={tab.id}
                type="button"
                onClick={() => setPlatformFilter(tab.id)}
                className={`rounded-full border px-2.5 py-1 text-[11px] font-medium transition ${
                  platformFilter === tab.id
                    ? "border-blue-500 bg-blue-500/20 text-drift-ink"
                    : "border-drift-line text-[var(--drift-ui-muted)] hover:text-drift-ink"
                }`}
              >
                {tab.label}
              </button>
            ))}
            <label className="ml-1 inline-flex cursor-pointer items-center gap-1.5 text-xs text-[var(--drift-ui-muted)]">
              <input
                type="checkbox"
                checked={onlyLive}
                onChange={(e) => setOnlyLive(e.target.checked)}
              />
              只看直播中
            </label>
            <label className="ml-1 inline-flex cursor-pointer items-center gap-1.5 text-xs text-[var(--drift-ui-muted)]">
              <input
                type="checkbox"
                checked={onlySpecial}
                onChange={(e) => setOnlySpecial(e.target.checked)}
              />
              ⭐ 只看特别关注
            </label>
          </div>

          <div className="relative">
            <Search
              size={12}
              className="pointer-events-none absolute left-2.5 top-1/2 -translate-y-1/2 text-[var(--drift-ui-muted)]"
            />
            <input
              type="text"
              value={searchQuery}
              onChange={(e) => setSearchQuery(e.target.value)}
              placeholder="搜索主播 / 标题 / 房间号"
              className="w-48 rounded-md border border-drift-line bg-[var(--drift-ui-workspace)] py-1 pl-7 pr-2.5 text-xs text-drift-ink outline-none"
            />
          </div>
        </div>

        {/* 主播展示区：仅「特别关注且正在直播」显示封面，其余采用高密度紧凑列表 */}
        {filteredStreamers.length === 0 ? (
          <div className="rounded-lg border border-dashed border-drift-line py-12 text-center text-xs text-[var(--drift-ui-muted)]">
            当前筛选条件下暂无主播，粘贴直播间链接即可添加到关注列表。
          </div>
        ) : (
          (() => {
            const featuredLive = filteredStreamers.filter(
              (item) => item.status === "live" && item.notify,
            );
            const compactList = filteredStreamers.filter(
              (item) => !(item.status === "live" && item.notify),
            );

            return (
              <div className="flex flex-col gap-3">
                {/* 区域一：⭐ 特别关注 · 正在直播（带封面卡片） */}
                {featuredLive.length > 0 ? (
                  <div className="flex flex-col gap-2">
                    <div className="flex items-center gap-1.5 text-[11px] font-semibold text-amber-400">
                      <Star size={12} className="fill-amber-400" />
                      <span>特别关注 · 正在直播 ({featuredLive.length})</span>
                    </div>
                    <div className="grid grid-cols-1 gap-3 sm:grid-cols-2 lg:grid-cols-3">
                      {featuredLive.map((item) => {
                        const plat = PLATFORM_META[item.platform] ?? {
                          label: item.platform,
                          badgeClass:
                            "border-drift-line text-[var(--drift-ui-muted)]",
                        };
                        const st =
                          STATUS_META[item.status] ?? STATUS_META.offline;
                        const displayName =
                          item.alias ||
                          item.anchorName ||
                          `房间 ${item.roomId}`;
                        const isBili = item.platform === "bilibili";
                        const activeSession = isBili
                          ? sessionByBiliRoomId.get(item.roomId)
                          : undefined;

                        return (
                          <article
                            key={item.id}
                            className="flex flex-col overflow-hidden rounded-lg border border-[#ff4757]/50 bg-[var(--drift-ui-workspace)] transition"
                          >
                            <div
                              role="button"
                              tabIndex={0}
                              onClick={() => void handleOpenUrl(item.roomUrl)}
                              onKeyDown={(e) => {
                                if (e.key === "Enter")
                                  void handleOpenUrl(item.roomUrl);
                              }}
                              className="relative aspect-video w-full cursor-pointer overflow-hidden bg-black/30"
                            >
                              {item.cover ? (
                                <img
                                  src={item.cover}
                                  alt={displayName}
                                  referrerPolicy="no-referrer"
                                  loading="lazy"
                                  className="h-full w-full object-cover transition duration-300 hover:scale-105"
                                />
                              ) : (
                                <div className="flex h-full w-full items-center justify-center text-xs text-[var(--drift-ui-muted)]">
                                  {plat.label} · {item.roomId}
                                </div>
                              )}
                              <span
                                className={`absolute left-2 top-2 rounded-full px-2 py-0.5 text-[10px] font-bold ${st.cls}`}
                              >
                                {st.label}
                              </span>
                              <span
                                className={`absolute right-2 top-2 rounded border px-1.5 py-0.5 text-[10px] font-semibold backdrop-blur-sm ${plat.badgeClass}`}
                              >
                                {plat.label}
                              </span>
                              {item.viewers ? (
                                <span className="absolute bottom-1.5 right-2 rounded bg-black/70 px-1.5 py-0.5 text-[10px] text-white">
                                  人气 {item.viewers}
                                </span>
                              ) : null}
                            </div>

                            <div className="flex flex-1 flex-col gap-2 p-2.5">
                              <div className="flex items-center gap-2">
                                <button
                                  type="button"
                                  title="点击打开直播间"
                                  onClick={() =>
                                    void handleOpenUrl(item.roomUrl)
                                  }
                                  className="shrink-0 rounded-full transition hover:ring-2 hover:ring-blue-400/70"
                                >
                                  {item.avatar ? (
                                    <img
                                      src={item.avatar}
                                      alt={displayName}
                                      referrerPolicy="no-referrer"
                                      className="h-7 w-7 rounded-full object-cover"
                                    />
                                  ) : (
                                    <div className="h-7 w-7 rounded-full bg-white/10" />
                                  )}
                                </button>
                                <div className="min-w-0 flex-1">
                                  <div
                                    className="truncate text-xs font-semibold"
                                    title={displayName}
                                  >
                                    {displayName}
                                  </div>
                                  <div className="truncate text-[10px] text-[var(--drift-ui-muted)]">
                                    房间 {item.roomId}
                                    {item.area ? ` · ${item.area}` : ""}
                                  </div>
                                </div>
                              </div>

                              <div
                                className="line-clamp-2 min-h-[2rem] text-[11px] text-[var(--drift-ui-muted)]"
                                title={item.title}
                              >
                                {item.title || "暂无直播标题"}
                              </div>

                              <div className="mt-auto flex items-center justify-between gap-1.5 border-t border-drift-line pt-2">
                                <div className="flex items-center gap-1.5">
                                  {isBili ? (
                                    <button
                                      type="button"
                                      onClick={() =>
                                        activeSession
                                          ? void onDisconnectSession(
                                              activeSession.sessionId,
                                            )
                                          : void onConnectBilibiliRoom(
                                              item.roomId,
                                            )
                                      }
                                      title={
                                        activeSession
                                          ? "点击断开该房间弹幕"
                                          : "连接该房间悬浮弹幕"
                                      }
                                      className={`inline-flex items-center gap-1 rounded px-2 py-1 text-[11px] font-medium ${
                                        activeSession
                                          ? "border border-emerald-500/40 bg-emerald-500/15 text-emerald-400 hover:bg-emerald-500/25"
                                          : "bg-blue-600 text-white hover:bg-blue-500"
                                      }`}
                                    >
                                      <Radio size={11} />
                                      {activeSession ? "已连弹幕" : "接入弹幕"}
                                    </button>
                                  ) : null}
                                </div>

                                <div className="flex items-center gap-1">
                                  <button
                                    type="button"
                                    title="已设为特别关注（开播弹桌面通知），点击取消"
                                    onClick={() =>
                                      void handleToggleSpecial(item)
                                    }
                                    className="inline-flex items-center gap-1 rounded border border-amber-400/50 bg-amber-400/15 px-1.5 py-1 text-[11px] text-amber-300 transition"
                                  >
                                    <Star
                                      size={11}
                                      className="fill-amber-400"
                                    />
                                    <span>特别关注</span>
                                  </button>
                                  <button
                                    type="button"
                                    title="删除关注"
                                    onClick={() => void handleDelete(item)}
                                    className="rounded border border-drift-line p-1 text-[var(--drift-ui-muted)] hover:border-red-500/50 hover:text-red-400"
                                  >
                                    <Trash2 size={12} />
                                  </button>
                                </div>
                              </div>
                            </div>
                          </article>
                        );
                      })}
                    </div>
                  </div>
                ) : null}

                {/* 区域二：其余主播（普通开播 / 轮播 / 未开播，紧凑无封面列表，提升查找效率） */}
                {compactList.length > 0 ? (
                  <div className="flex flex-col gap-1.5">
                    {featuredLive.length > 0 ? (
                      <div className="text-[11px] font-semibold text-[var(--drift-ui-muted)]">
                        其他关注 ({compactList.length})
                      </div>
                    ) : null}
                    <div className="divide-y divide-drift-line overflow-hidden rounded-lg border border-drift-line bg-[var(--drift-ui-workspace)]">
                      {compactList.map((item) => {
                        const plat = PLATFORM_META[item.platform] ?? {
                          label: item.platform,
                          badgeClass:
                            "border-drift-line text-[var(--drift-ui-muted)]",
                        };
                        const st =
                          STATUS_META[item.status] ?? STATUS_META.offline;
                        const displayName =
                          item.alias ||
                          item.anchorName ||
                          `房间 ${item.roomId}`;
                        const isBili = item.platform === "bilibili";
                        const activeSession = isBili
                          ? sessionByBiliRoomId.get(item.roomId)
                          : undefined;
                        const isOffline = item.status === "offline";

                        return (
                          <div
                            key={item.id}
                            className={`flex flex-wrap items-center justify-between gap-2 px-3 py-2 transition hover:bg-white/[0.03] ${
                              isOffline ? "opacity-70 hover:opacity-100" : ""
                            }`}
                          >
                            {/* 左侧：点击头像打开直播间 + 名称 + 状态/平台徽章 + 标题 */}
                            <div className="flex min-w-0 flex-1 items-center gap-2.5">
                              <button
                                type="button"
                                title="点击头像打开直播间"
                                onClick={() => void handleOpenUrl(item.roomUrl)}
                                className="shrink-0 rounded-full transition hover:ring-2 hover:ring-blue-400/70"
                              >
                                {item.avatar ? (
                                  <img
                                    src={item.avatar}
                                    alt={displayName}
                                    referrerPolicy="no-referrer"
                                    className={`h-8 w-8 rounded-full object-cover ${
                                      isOffline ? "grayscale-[50%]" : ""
                                    }`}
                                  />
                                ) : (
                                  <div className="h-8 w-8 rounded-full bg-white/10" />
                                )}
                              </button>

                              <div className="min-w-0 flex-1">
                                <div className="flex flex-wrap items-center gap-1.5">
                                  <span
                                    className="truncate text-xs font-semibold"
                                    title={displayName}
                                  >
                                    {displayName}
                                  </span>
                                  <span
                                    className={`rounded border px-1.5 py-0.2 text-[10px] font-semibold ${plat.badgeClass}`}
                                  >
                                    {plat.label}
                                  </span>
                                  <span
                                    className={`rounded-full px-1.5 py-0.2 text-[10px] font-semibold ${st.cls}`}
                                  >
                                    {st.label}
                                  </span>
                                  {item.status === "live" && item.viewers ? (
                                    <span className="text-[10px] text-[var(--drift-ui-muted)]">
                                      人气 {item.viewers}
                                    </span>
                                  ) : null}
                                  <span className="text-[10px] text-[var(--drift-ui-muted)]">
                                    #{item.roomId}
                                    {item.area ? ` · ${item.area}` : ""}
                                  </span>
                                </div>
                                <div
                                  className="truncate text-[11px] text-[var(--drift-ui-muted)]"
                                  title={
                                    item.status === "error"
                                      ? item.errorMsg
                                      : item.title
                                  }
                                >
                                  {item.status === "error"
                                    ? item.errorMsg || "状态获取失败"
                                    : item.title || "暂无直播标题"}
                                </div>
                              </div>
                            </div>

                            {/* 右侧：紧凑操作按钮 */}
                            <div className="flex shrink-0 items-center gap-1.5">
                              {isBili ? (
                                <button
                                  type="button"
                                  onClick={() =>
                                    activeSession
                                      ? void onDisconnectSession(
                                          activeSession.sessionId,
                                        )
                                      : void onConnectBilibiliRoom(item.roomId)
                                  }
                                  className={`inline-flex items-center gap-1 rounded px-2 py-1 text-[11px] font-medium ${
                                    activeSession
                                      ? "border border-emerald-500/40 bg-emerald-500/15 text-emerald-400 hover:bg-emerald-500/25"
                                      : "bg-blue-600 text-white hover:bg-blue-500"
                                  }`}
                                >
                                  <Radio size={11} />
                                  {activeSession ? "已连弹幕" : "接入弹幕"}
                                </button>
                              ) : null}
                              <button
                                type="button"
                                title={
                                  item.notify
                                    ? "已设为特别关注（开播弹桌面通知），点击取消"
                                    : "设为特别关注（开播弹桌面通知，开播时置顶展示封面）"
                                }
                                onClick={() => void handleToggleSpecial(item)}
                                className={`inline-flex items-center gap-1 rounded border px-1.5 py-1 text-[11px] transition ${
                                  item.notify
                                    ? "border-amber-400/50 bg-amber-400/15 text-amber-300"
                                    : "border-drift-line text-[var(--drift-ui-muted)] hover:text-drift-ink"
                                }`}
                              >
                                <Star
                                  size={11}
                                  className={
                                    item.notify ? "fill-amber-400" : ""
                                  }
                                />
                                <span>特别关注</span>
                              </button>
                              <button
                                type="button"
                                title="删除关注"
                                onClick={() => void handleDelete(item)}
                                className="rounded border border-drift-line p-1 text-[var(--drift-ui-muted)] hover:border-red-500/50 hover:text-red-400"
                              >
                                <Trash2 size={12} />
                              </button>
                            </div>
                          </div>
                        );
                      })}
                    </div>
                  </div>
                ) : null}
              </div>
            );
          })()
        )}

        {/* 近期通知记录 */}
        {snapshot && snapshot.events.length > 0 ? (
          <div className="rounded-lg border border-drift-line bg-[var(--drift-ui-workspace)] p-3">
            <div className="mb-2 text-xs font-semibold text-[var(--drift-ui-muted)]">
              近期特别关注开播通知记录
            </div>
            <div className="flex flex-col divide-y divide-drift-line">
              {snapshot.events.map((ev, idx) => (
                <div
                  key={`${ev.time}-${idx}`}
                  className="flex items-center justify-between gap-2 py-1.5 text-xs"
                >
                  <div className="min-w-0 truncate">
                    <span className="mr-2 font-mono text-[10px] text-[var(--drift-ui-muted)]">
                      {ev.time}
                    </span>
                    <span className="font-medium">{ev.title}</span>
                    <span className="ml-1.5 text-[var(--drift-ui-muted)]">
                      {ev.message}
                    </span>
                  </div>
                  {ev.url ? (
                    <button
                      type="button"
                      onClick={() => void handleOpenUrl(ev.url)}
                      className="shrink-0 text-[11px] text-blue-400 hover:underline"
                    >
                      打开
                    </button>
                  ) : null}
                </div>
              ))}
            </div>
          </div>
        ) : null}
      </div>
    </div>
  );
}
