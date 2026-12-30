use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use chrono::{Local, TimeZone};
use futures_util::stream::{self, StreamExt};
use reqwest::header::{COOKIE, REFERER};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_opener::OpenerExt;
use tokio::sync::{Mutex, Notify};

const CONFIG_FILE_NAME: &str = "live-monitor.json";
const DEFAULT_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/126.0.0.0 Safari/537.36";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct MonitorSettings {
    pub poll_interval: u64,
    pub notify_enabled: bool,
    pub ignore_loop: bool,
    pub notify_on_startup: bool,
}

impl Default for MonitorSettings {
    fn default() -> Self {
        Self {
            poll_interval: 45,
            notify_enabled: true,
            ignore_loop: true,
            notify_on_startup: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MonitoredStreamer {
    pub id: String,
    pub platform: String,
    pub room_id: String,
    pub alias: String,
    pub notify: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct PersistedMonitorConfig {
    settings: MonitorSettings,
    streamers: Vec<MonitoredStreamer>,
}

impl Default for PersistedMonitorConfig {
    fn default() -> Self {
        Self {
            settings: MonitorSettings::default(),
            streamers: vec![
                MonitoredStreamer {
                    id: "demo-bili-6".to_string(),
                    platform: "bilibili".to_string(),
                    room_id: "6".to_string(),
                    alias: "哔哩哔哩英雄联盟赛事".to_string(),
                    notify: true,
                },
                MonitoredStreamer {
                    id: "demo-douyu-9999".to_string(),
                    platform: "douyu".to_string(),
                    room_id: "9999".to_string(),
                    alias: "yyfyyf".to_string(),
                    notify: true,
                },
                MonitoredStreamer {
                    id: "demo-douyin-80017709309".to_string(),
                    platform: "douyin".to_string(),
                    room_id: "80017709309".to_string(),
                    alias: "东方甄选".to_string(),
                    notify: true,
                },
            ],
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct StreamStatus {
    pub platform: String,
    pub room_id: String,
    pub status: String, // live | loop | offline | error | loading
    pub title: String,
    pub anchor_name: String,
    pub avatar: String,
    pub cover: String,
    pub area: String,
    pub viewers: String,
    pub room_url: String,
    pub live_since: String,
    pub error_msg: String,
    pub checked_at: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MonitorStreamerView {
    pub id: String,
    pub platform: String,
    pub room_id: String,
    pub alias: String,
    pub notify: bool,
    pub status: String,
    pub title: String,
    pub anchor_name: String,
    pub avatar: String,
    pub cover: String,
    pub area: String,
    pub viewers: String,
    pub room_url: String,
    pub live_since: String,
    pub error_msg: String,
    pub checked_at: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MonitorEvent {
    pub time: String,
    pub title: String,
    pub message: String,
    pub url: String,
    pub notified: bool,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MonitorSnapshot {
    pub settings: MonitorSettings,
    pub streamers: Vec<MonitorStreamerView>,
    pub is_refreshing: bool,
    pub last_refresh_at: f64,
    pub next_refresh_at: f64,
    pub events: Vec<MonitorEvent>,
    pub server_time: f64,
}

struct MonitorInner {
    config_path: Option<PathBuf>,
    config: PersistedMonitorConfig,
    statuses: HashMap<String, StreamStatus>,
    prev_live_state: HashMap<String, String>,
    initialized: bool,
    is_refreshing: bool,
    last_refresh_at: f64,
    next_refresh_at: f64,
    events: Vec<MonitorEvent>,
}

impl Default for MonitorInner {
    fn default() -> Self {
        Self {
            config_path: None,
            config: PersistedMonitorConfig::default(),
            statuses: HashMap::new(),
            prev_live_state: HashMap::new(),
            initialized: false,
            is_refreshing: false,
            last_refresh_at: 0.0,
            next_refresh_at: 0.0,
            events: Vec::new(),
        }
    }
}

#[derive(Clone, Default)]
pub struct LiveMonitorState {
    inner: Arc<Mutex<MonitorInner>>,
    wake: Arc<Notify>,
}

fn now_secs() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

fn resolve_config_path(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app
        .path()
        .app_config_dir()
        .map_err(|e| format!("无法获取配置目录: {e}"))?;
    fs::create_dir_all(&dir).map_err(|e| format!("无法创建配置目录: {e}"))?;
    Ok(dir.join(CONFIG_FILE_NAME))
}

fn load_config_from_disk(path: &Path) -> PersistedMonitorConfig {
    if !path.exists() {
        let cfg = PersistedMonitorConfig::default();
        let _ = save_config_to_disk(path, &cfg);
        return cfg;
    }
    match fs::read_to_string(path) {
        Ok(raw) => serde_json::from_str::<PersistedMonitorConfig>(&raw).unwrap_or_default(),
        Err(_) => PersistedMonitorConfig::default(),
    }
}

fn save_config_to_disk(path: &Path, cfg: &PersistedMonitorConfig) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("创建目录失败: {e}"))?;
    }
    let body = serde_json::to_string_pretty(cfg).map_err(|e| format!("序列化配置失败: {e}"))?;
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, body).map_err(|e| format!("写入临时配置失败: {e}"))?;
    fs::rename(&tmp, path).map_err(|e| format!("替换配置文件失败: {e}"))?;
    Ok(())
}

fn platform_label(platform: &str) -> &'static str {
    match platform {
        "bilibili" => "B站",
        "douyu" => "斗鱼",
        "douyin" => "抖音",
        _ => "直播",
    }
}

fn format_count(n: u64) -> String {
    if n == 0 {
        return String::new();
    }
    if n >= 10_000 {
        format!("{:.1}万", (n as f64) / 10_000.0)
    } else {
        n.to_string()
    }
}

pub fn parse_room_input(
    raw_input: &str,
    platform_hint: Option<&str>,
) -> Result<(String, String), String> {
    let text = raw_input.trim();
    if text.is_empty() {
        return Err("请输入直播间链接或房间号".to_string());
    }

    if let Some(start) = text.find("http://").or_else(|| text.find("https://")) {
        let rest = &text[start..];
        let url = rest.split_whitespace().next().unwrap_or(rest);
        let without_scheme = url
            .strip_prefix("https://")
            .or_else(|| url.strip_prefix("http://"))
            .unwrap_or(url);
        let (host_port, path_query) = match without_scheme.find('/') {
            Some(i) => (&without_scheme[..i], &without_scheme[i + 1..]),
            None => (without_scheme, ""),
        };
        let host = host_port.to_ascii_lowercase();
        let (path_only, query) = match path_query.find('?') {
            Some(i) => (&path_query[..i], &path_query[i + 1..]),
            None => (path_query, ""),
        };
        let segments: Vec<&str> = path_only.split('/').filter(|s| !s.is_empty()).collect();

        if host.contains("bilibili.com") {
            for seg in segments {
                if !seg.is_empty() && seg.chars().all(|c| c.is_ascii_digit()) {
                    return Ok(("bilibili".to_string(), seg.to_string()));
                }
            }
            return Err("无法从 B站 链接中提取房间号".to_string());
        }

        if host.contains("douyu.com") {
            for pair in query.split('&') {
                if let Some(val) = pair.strip_prefix("rid=") {
                    if !val.is_empty() && val.chars().all(|c| c.is_ascii_digit()) {
                        return Ok(("douyu".to_string(), val.to_string()));
                    }
                }
            }
            for seg in segments.into_iter().rev() {
                if !seg.is_empty() && seg.chars().all(|c| c.is_ascii_digit()) {
                    return Ok(("douyu".to_string(), seg.to_string()));
                }
            }
            return Err("无法从斗鱼链接中提取房间号".to_string());
        }

        if host.contains("douyin.com") {
            if let Some(last) = segments.last() {
                if !last.is_empty() && last.chars().all(|c| c.is_ascii_digit()) {
                    return Ok(("douyin".to_string(), (*last).to_string()));
                }
            }
            return Err(
                "无法从抖音直播链接中提取房间号（请使用 live.douyin.com/房间号 格式）".to_string(),
            );
        }

        return Err(format!("暂不支持的直播平台域名: {host}"));
    }

    let plat = match platform_hint {
        Some("bilibili") | Some("douyu") | Some("douyin") => platform_hint.unwrap().to_string(),
        _ => return Err("输入纯房间号时，请选择对应的直播平台".to_string()),
    };
    let cleaned: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    if cleaned.is_empty() {
        return Err("房间号不能为空".to_string());
    }
    Ok((plat, cleaned))
}

async fn fetch_bilibili(client: &reqwest::Client, room_id: &str) -> StreamStatus {
    let checked_at = now_secs();
    let fallback_url = format!("https://live.bilibili.com/{room_id}");

    let resp = match client
        .get("https://api.live.bilibili.com/room/v1/Room/get_info")
        .query(&[("room_id", room_id)])
        .header(REFERER, "https://live.bilibili.com/")
        .send()
        .await
    {
        Ok(r) => r,
        Err(e) => {
            return StreamStatus {
                platform: "bilibili".into(),
                room_id: room_id.into(),
                status: "error".into(),
                room_url: fallback_url,
                error_msg: e.to_string(),
                checked_at,
                ..Default::default()
            }
        }
    };

    let data: Value = match resp.json().await {
        Ok(v) => v,
        Err(e) => {
            return StreamStatus {
                platform: "bilibili".into(),
                room_id: room_id.into(),
                status: "error".into(),
                room_url: fallback_url,
                error_msg: e.to_string(),
                checked_at,
                ..Default::default()
            }
        }
    };

    if data.get("code").and_then(Value::as_i64) != Some(0) || data.get("data").is_none() {
        let msg = data
            .get("message")
            .or_else(|| data.get("msg"))
            .and_then(Value::as_str)
            .unwrap_or("B站接口返回异常");
        return StreamStatus {
            platform: "bilibili".into(),
            room_id: room_id.into(),
            status: "error".into(),
            room_url: fallback_url,
            error_msg: msg.to_string(),
            checked_at,
            ..Default::default()
        };
    }

    let info = &data["data"];
    let live_status = info.get("live_status").and_then(Value::as_i64).unwrap_or(0);
    let status = match live_status {
        1 => "live",
        2 => "loop",
        _ => "offline",
    };

    let mut anchor_name = String::new();
    let mut avatar = String::new();
    if let Some(uid) = info.get("uid").and_then(Value::as_u64) {
        if let Ok(m_resp) = client
            .get("https://api.live.bilibili.com/live_user/v1/Master/info")
            .query(&[("uid", uid.to_string())])
            .header(REFERER, "https://live.bilibili.com/")
            .send()
            .await
        {
            if let Ok(m_val) = m_resp.json::<Value>().await {
                if let Some(m_info) = m_val.get("data").and_then(|d| d.get("info")) {
                    anchor_name = m_info
                        .get("uname")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string();
                    avatar = m_info
                        .get("face")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string();
                }
            }
        }
    }

    let cover = info
        .get("user_cover")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .or_else(|| info.get("keyframe").and_then(Value::as_str))
        .unwrap_or("")
        .to_string();

    let live_time_raw = info.get("live_time").and_then(Value::as_str).unwrap_or("");
    let live_since = if status == "live" && !live_time_raw.starts_with("0000-") {
        live_time_raw.to_string()
    } else {
        String::new()
    };

    let real_room_id = info
        .get("room_id")
        .and_then(Value::as_u64)
        .map(|n| n.to_string())
        .unwrap_or_else(|| room_id.to_string());

    let area = info
        .get("area_name")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .or_else(|| info.get("parent_area_name").and_then(Value::as_str))
        .unwrap_or("")
        .to_string();

    let online = info.get("online").and_then(Value::as_u64).unwrap_or(0);

    StreamStatus {
        platform: "bilibili".into(),
        room_id: room_id.into(),
        status: status.into(),
        title: info
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        anchor_name,
        avatar,
        cover,
        area,
        viewers: if status == "live" {
            format_count(online)
        } else {
            String::new()
        },
        room_url: format!("https://live.bilibili.com/{real_room_id}"),
        live_since,
        error_msg: String::new(),
        checked_at,
    }
}

async fn fetch_douyu(client: &reqwest::Client, room_id: &str) -> StreamStatus {
    let checked_at = now_secs();
    let room_url = format!("https://www.douyu.com/{room_id}");

    let resp = match client
        .get(format!("https://www.douyu.com/betard/{room_id}"))
        .header(REFERER, "https://www.douyu.com/")
        .send()
        .await
    {
        Ok(r) => r,
        Err(e) => {
            return StreamStatus {
                platform: "douyu".into(),
                room_id: room_id.into(),
                status: "error".into(),
                room_url,
                error_msg: e.to_string(),
                checked_at,
                ..Default::default()
            }
        }
    };

    if !resp.status().is_success() {
        return StreamStatus {
            platform: "douyu".into(),
            room_id: room_id.into(),
            status: "error".into(),
            room_url,
            error_msg: format!("HTTP {}", resp.status().as_u16()),
            checked_at,
            ..Default::default()
        };
    }

    let data: Value = match resp.json().await {
        Ok(v) => v,
        Err(e) => {
            return StreamStatus {
                platform: "douyu".into(),
                room_id: room_id.into(),
                status: "error".into(),
                room_url,
                error_msg: e.to_string(),
                checked_at,
                ..Default::default()
            }
        }
    };

    let Some(room) = data.get("room").filter(|v| v.is_object()) else {
        return StreamStatus {
            platform: "douyu".into(),
            room_id: room_id.into(),
            status: "error".into(),
            room_url,
            error_msg: "未找到斗鱼房间信息".into(),
            checked_at,
            ..Default::default()
        };
    };

    let show_status = room
        .get("show_status")
        .and_then(|v| v.as_i64().or_else(|| v.as_str().and_then(|s| s.parse().ok())))
        .unwrap_or(0);
    let video_loop = room
        .get("videoLoop")
        .and_then(|v| v.as_i64().or_else(|| v.as_str().and_then(|s| s.parse().ok())))
        .unwrap_or(0);

    let status = if show_status == 1 && video_loop == 0 {
        "live"
    } else if show_status == 1 && video_loop == 1 {
        "loop"
    } else {
        "offline"
    };

    let avatar = room
        .get("avatar")
        .and_then(|av| {
            av.get("big")
                .or_else(|| av.get("middle"))
                .or_else(|| av.get("small"))
                .and_then(Value::as_str)
                .or_else(|| av.as_str())
        })
        .unwrap_or("")
        .to_string();

    let live_since = if status == "live" {
        room.get("show_time")
            .and_then(|v| v.as_i64().or_else(|| v.as_str().and_then(|s| s.parse().ok())))
            .and_then(|ts| Local.timestamp_opt(ts, 0).single())
            .map(|dt| dt.format("%Y-%m-%d %H:%M:%S").to_string())
            .unwrap_or_default()
    } else {
        String::new()
    };

    let hot = room
        .get("room_biz_all")
        .and_then(|b| b.get("hot"))
        .and_then(|v| v.as_u64().or_else(|| v.as_str().and_then(|s| s.parse().ok())))
        .or_else(|| room.get("online").and_then(Value::as_u64))
        .unwrap_or(0);

    let area = data
        .get("game")
        .and_then(|g| g.get("tag_name"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();

    StreamStatus {
        platform: "douyu".into(),
        room_id: room_id.into(),
        status: status.into(),
        title: room
            .get("room_name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        anchor_name: room
            .get("owner_name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        avatar,
        cover: room
            .get("room_pic")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        area,
        viewers: if status == "live" {
            format_count(hot)
        } else {
            String::new()
        },
        room_url,
        live_since,
        error_msg: String::new(),
        checked_at,
    }
}

fn extract_douyin_room_info(html: &str) -> Option<Value> {
    let marker = "self.__pace_f.push([1,\"";
    let end_marker = "\"])</script>";
    let mut cursor = 0;

    while let Some(rel_start) = html[cursor..].find(marker) {
        let chunk_start = cursor + rel_start + marker.len();
        let Some(rel_end) = html[chunk_start..].find(end_marker) else {
            break;
        };
        let chunk = &html[chunk_start..chunk_start + rel_end];
        cursor = chunk_start + rel_end + end_marker.len();

        if !chunk.contains("roomStore") || !chunk.contains("roomInfo") {
            continue;
        }
        if !chunk.contains("\\\"room\\\":{") && !chunk.contains("\"room\":{") {
            continue;
        }

        let quoted = format!("\"{chunk}\"");
        let Ok(unescaped) = serde_json::from_str::<String>(&quoted) else {
            continue;
        };

        let Some(store_idx) = unescaped.find("\"roomStore\":") else {
            continue;
        };
        let after_key = &unescaped[store_idx + "\"roomStore\":".len()..];
        let Some(brace_offset) = after_key.find('{') else {
            continue;
        };
        let json_slice = &after_key[brace_offset..];
        let mut de = serde_json::Deserializer::from_str(json_slice).into_iter::<Value>();
        if let Some(Ok(room_store)) = de.next() {
            if let Some(room_info) = room_store.get("roomInfo") {
                if room_info.is_object() && !room_info.as_object().map(|m| m.is_empty()).unwrap_or(true) {
                    return Some(room_info.clone());
                }
            }
        }
    }
    None
}

async fn fetch_douyin(client: &reqwest::Client, room_id: &str) -> StreamStatus {
    let checked_at = now_secs();
    let room_url = format!("https://live.douyin.com/{room_id}");

    let resp = match client
        .get(&room_url)
        .header(REFERER, "https://live.douyin.com/")
        .header(COOKIE, "__ac_nonce=066789abcdef012345678")
        .send()
        .await
    {
        Ok(r) => r,
        Err(e) => {
            return StreamStatus {
                platform: "douyin".into(),
                room_id: room_id.into(),
                status: "error".into(),
                room_url,
                error_msg: e.to_string(),
                checked_at,
                ..Default::default()
            }
        }
    };

    if !resp.status().is_success() {
        return StreamStatus {
            platform: "douyin".into(),
            room_id: room_id.into(),
            status: "error".into(),
            room_url,
            error_msg: format!("HTTP {}", resp.status().as_u16()),
            checked_at,
            ..Default::default()
        };
    }

    let html = match resp.text().await {
        Ok(t) => t,
        Err(e) => {
            return StreamStatus {
                platform: "douyin".into(),
                room_id: room_id.into(),
                status: "error".into(),
                room_url,
                error_msg: e.to_string(),
                checked_at,
                ..Default::default()
            }
        }
    };

    let Some(room_info) = extract_douyin_room_info(&html) else {
        return StreamStatus {
            platform: "douyin".into(),
            room_id: room_id.into(),
            status: "error".into(),
            room_url,
            error_msg: "未能解析抖音直播间数据（可能房间号无效或触发临时风控）".into(),
            checked_at,
            ..Default::default()
        };
    };

    let room = room_info.get("room").unwrap_or(&Value::Null);
    let anchor = room_info
        .get("anchor")
        .or_else(|| room.get("owner"))
        .unwrap_or(&Value::Null);

    let raw_status = room.get("status").and_then(Value::as_i64).unwrap_or(4);
    let status = if raw_status == 2 { "live" } else { "offline" };

    let cover = room
        .get("cover")
        .and_then(|c| c.get("url_list"))
        .and_then(Value::as_array)
        .and_then(|arr| arr.first())
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();

    let avatar = anchor
        .get("avatar_thumb")
        .and_then(|c| c.get("url_list"))
        .and_then(Value::as_array)
        .and_then(|arr| arr.first())
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();

    let viewers = if status == "live" {
        room.get("user_count_str")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string())
            .unwrap_or_else(|| {
                format_count(room.get("user_count").and_then(Value::as_u64).unwrap_or(0))
            })
    } else {
        String::new()
    };

    let area = room_info
        .get("partition_road_map")
        .and_then(|p| {
            p.get("sub_partition")
                .and_then(|sp| sp.get("title"))
                .or_else(|| p.get("partition").and_then(|mp| mp.get("title")))
        })
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();

    StreamStatus {
        platform: "douyin".into(),
        room_id: room_id.into(),
        status: status.into(),
        title: room
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        anchor_name: anchor
            .get("nickname")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        avatar,
        cover,
        area,
        viewers,
        room_url,
        live_since: String::new(),
        error_msg: String::new(),
        checked_at,
    }
}

async fn fetch_stream_status(
    client: &reqwest::Client,
    platform: &str,
    room_id: &str,
) -> StreamStatus {
    match platform {
        "bilibili" => fetch_bilibili(client, room_id).await,
        "douyu" => fetch_douyu(client, room_id).await,
        "douyin" => fetch_douyin(client, room_id).await,
        _ => StreamStatus {
            platform: platform.into(),
            room_id: room_id.into(),
            status: "error".into(),
            error_msg: format!("不支持的平台: {platform}"),
            checked_at: now_secs(),
            ..Default::default()
        },
    }
}

fn escape_xml(input: &str) -> String {
    input
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

fn base64_encode(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((triple >> 6) & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(triple & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

async fn cache_toast_avatar(
    client: &reqwest::Client,
    platform: &str,
    room_id: &str,
    avatar_url: &str,
) -> Option<String> {
    let url = avatar_url.trim();
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return None;
    }
    let dir = std::env::temp_dir().join("drift-toast-cache");
    let _ = fs::create_dir_all(&dir);
    let ext = if url.to_ascii_lowercase().contains(".png") {
        "png"
    } else if url.to_ascii_lowercase().contains(".webp") {
        "webp"
    } else {
        "jpg"
    };
    let file_path = dir.join(format!("{platform}-{room_id}.{ext}"));

    // 7 天内直接复用本地缓存，秒级弹窗
    let need_download = match fs::metadata(&file_path).and_then(|m| m.modified()) {
        Ok(modified) => SystemTime::now()
            .duration_since(modified)
            .map(|d| d > Duration::from_secs(7 * 24 * 3600))
            .unwrap_or(true),
        Err(_) => true,
    };

    if need_download {
        if let Ok(resp) = client
            .get(url)
            .timeout(Duration::from_secs(4))
            .send()
            .await
        {
            if resp.status().is_success() {
                if let Ok(bytes) = resp.bytes().await {
                    if !bytes.is_empty() {
                        let _ = fs::write(&file_path, &bytes);
                    }
                }
            }
        }
    }

    if file_path.exists() {
        let normalized = file_path.to_string_lossy().replace('\\', "/");
        Some(format!("file:///{normalized}"))
    } else {
        None
    }
}

#[cfg(target_os = "windows")]
fn send_windows_toast_sync(
    title: &str,
    message: &str,
    launch_url: &str,
    avatar_file_uri: Option<&str>,
    actions: &[(&str, &str)],
) -> (bool, String) {
    use std::os::windows::process::CommandExt;
    use std::process::Command;

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let safe_title = escape_xml(title);
    let safe_msg = escape_xml(message);
    let safe_url = escape_xml(launch_url);

    let launch_attr = if safe_url.is_empty() {
        String::new()
    } else {
        format!(r#" activationType="protocol" launch="{safe_url}""#)
    };
    let avatar_xml = match avatar_file_uri {
        Some(uri) if !uri.is_empty() => format!(
            r#"<image placement="appLogoOverride" hint-crop="circle" src="{}"/>"#,
            escape_xml(uri)
        ),
        _ => String::new(),
    };
    let msg_xml = if safe_msg.is_empty() {
        String::new()
    } else {
        format!("<text>{safe_msg}</text>")
    };
    let actions_xml = if actions.is_empty() {
        String::new()
    } else {
        let mut buf = String::from("<actions>");
        for (label, arg) in actions {
            if !arg.is_empty() {
                buf.push_str(&format!(
                    r#"<action content="{}" activationType="protocol" arguments="{}"/>"#,
                    escape_xml(label),
                    escape_xml(arg)
                ));
            }
        }
        buf.push_str("</actions>");
        buf
    };

    let toast_xml = format!(
        r#"<toast{launch_attr}><visual><binding template="ToastGeneric">{avatar_xml}<text>{safe_title}</text>{msg_xml}</binding></visual>{actions_xml}</toast>"#
    );

    let ps_script = format!(
        r#"$ErrorActionPreference = 'Stop'
[Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime] | Out-Null
[Windows.Data.Xml.Dom.XmlDocument, Windows.Data.Xml.Dom.XmlDocument, ContentType = WindowsRuntime] | Out-Null
$xml = New-Object Windows.Data.Xml.Dom.XmlDocument
$xml.LoadXml(@'
{toast_xml}
'@)
$appId = '{{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}}\WindowsPowerShell\v1.0\powershell.exe'
$toast = [Windows.UI.Notifications.ToastNotification]::new($xml)
[Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier($appId).Show($toast)
"#
    );

    let utf16_bytes: Vec<u8> = ps_script
        .encode_utf16()
        .flat_map(|u| u.to_le_bytes())
        .collect();
    let encoded = base64_encode(&utf16_bytes);

    match Command::new("powershell")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-WindowStyle",
            "Hidden",
            "-EncodedCommand",
            &encoded,
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
    {
        Ok(out) if out.status.success() => (true, "通知已发送".to_string()),
        Ok(out) => {
            let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
            (
                false,
                if err.is_empty() {
                    "系统通知返回非零状态".to_string()
                } else {
                    err
                },
            )
        }
        Err(e) => (false, e.to_string()),
    }
}

#[cfg(not(target_os = "windows"))]
fn send_windows_toast_sync(
    _title: &str,
    _message: &str,
    _launch_url: &str,
    _avatar_file_uri: Option<&str>,
    _actions: &[(&str, &str)],
) -> (bool, String) {
    (false, "当前系统暂未启用原生 Toast 通知".to_string())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct IpcEndpointInfo {
    port: u16,
    token: String,
}

fn ipc_endpoint_file() -> PathBuf {
    std::env::temp_dir().join("drift-live-monitor-ipc.json")
}

fn find_protocol_arg() -> Option<String> {
    std::env::args()
        .skip(1)
        .find(|arg| arg.trim().to_ascii_lowercase().starts_with("drift://"))
        .map(|s| s.trim().to_string())
}

/// 若通过 `drift://...` 协议拉起且已有运行中的 Drift 主进程，则通过本地回环 IPC 转发并立即返回 true。
pub fn try_forward_protocol_arg() -> bool {
    let Some(uri) = find_protocol_arg() else {
        return false;
    };
    let Ok(raw) = fs::read_to_string(ipc_endpoint_file()) else {
        return false;
    };
    let Ok(info) = serde_json::from_str::<IpcEndpointInfo>(&raw) else {
        return false;
    };

    use std::io::Write;
    use std::net::{SocketAddr, TcpStream};

    let addr = SocketAddr::from(([127, 0, 0, 1], info.port));
    if let Ok(mut stream) = TcpStream::connect_timeout(&addr, Duration::from_millis(400)) {
        let _ = stream.set_write_timeout(Some(Duration::from_millis(400)));
        let line = format!("{} {}\n", info.token, uri);
        if stream.write_all(line.as_bytes()).is_ok() {
            let _ = stream.flush();
            return true;
        }
    }
    false
}

#[cfg(target_os = "windows")]
fn register_drift_protocol() {
    use std::os::windows::process::CommandExt;
    use std::process::Command;

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let Ok(exe_path) = std::env::current_exe() else {
        return;
    };
    let exe_str = exe_path.to_string_lossy();
    let open_cmd = format!(r#""{exe_str}" "%1""#);

    let _ = Command::new("reg")
        .args([
            "add",
            r"HKCU\Software\Classes\drift",
            "/ve",
            "/d",
            "URL:Drift Protocol",
            "/f",
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output();
    let _ = Command::new("reg")
        .args([
            "add",
            r"HKCU\Software\Classes\drift",
            "/v",
            "URL Protocol",
            "/d",
            "",
            "/f",
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output();
    let _ = Command::new("reg")
        .args([
            "add",
            r"HKCU\Software\Classes\drift\shell\open\command",
            "/ve",
            "/d",
            &open_cmd,
            "/f",
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output();
}

#[cfg(not(target_os = "windows"))]
fn register_drift_protocol() {}

fn handle_protocol_uri(app: &AppHandle, uri: &str) {
    let trimmed = uri.trim();
    let Some(rest) = trimmed
        .strip_prefix("drift://")
        .or_else(|| trimmed.strip_prefix("DRIFT://"))
    else {
        return;
    };
    let (action_part, query) = match rest.split_once('?') {
        Some((a, q)) => (a.trim_end_matches('/'), q),
        None => (rest.trim_end_matches('/'), ""),
    };

    let mut room_id_opt: Option<u64> = None;
    for pair in query.split('&') {
        if let Some(val) = pair.strip_prefix("room_id=") {
            if let Ok(parsed) = val.trim().parse::<u64>() {
                room_id_opt = Some(parsed);
            }
        }
    }

    if action_part.eq_ignore_ascii_case("connect-danmaku") {
        if let Some(room_id) = room_id_opt {
            tracing::info!(
                target: "drift::live_monitor",
                room_id,
                "connecting bilibili danmaku from toast action"
            );
            let _ = crate::bilibili::ws::connect_bilibili_room(app.clone(), room_id);
            if let Some(main_win) = app.get_webview_window("main") {
                let _ = main_win.show();
            }
        }
    }
}

fn start_ipc_server(app: AppHandle) {
    register_drift_protocol();
    let token = format!(
        "{:x}-{:x}",
        std::process::id(),
        (now_secs() * 1_000_000.0) as u64
    );

    tauri::async_runtime::spawn(async move {
        use tokio::io::{AsyncBufReadExt, BufReader};
        use tokio::net::TcpListener;

        let Ok(listener) = TcpListener::bind("127.0.0.1:0").await else {
            return;
        };
        let Ok(local_addr) = listener.local_addr() else {
            return;
        };
        let info = IpcEndpointInfo {
            port: local_addr.port(),
            token: token.clone(),
        };
        if let Ok(body) = serde_json::to_string(&info) {
            let _ = fs::write(ipc_endpoint_file(), body);
        }

        // 如果本次是冷启动且命令行自带 drift:// 参数，延迟 1 秒执行
        if let Some(initial_uri) = find_protocol_arg() {
            let app_clone = app.clone();
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(Duration::from_secs(1)).await;
                handle_protocol_uri(&app_clone, &initial_uri);
            });
        }

        loop {
            let Ok((socket, _)) = listener.accept().await else {
                continue;
            };
            let expected = token.clone();
            let app_handle = app.clone();
            tauri::async_runtime::spawn(async move {
                let mut reader = BufReader::new(socket);
                let mut line = String::new();
                if reader.read_line(&mut line).await.is_ok() {
                    let trimmed = line.trim();
                    if let Some((recv_token, uri)) = trimmed.split_once(' ') {
                        if recv_token == expected {
                            handle_protocol_uri(&app_handle, uri);
                        }
                    }
                }
            });
        }
    });
}

fn should_notify(
    old_status: Option<&str>,
    new_status: &str,
    ignore_loop: bool,
    notify_on_startup: bool,
) -> bool {
    if new_status == "live" {
        return match old_status {
            None => notify_on_startup,
            Some(prev) => prev != "live",
        };
    }
    if new_status == "loop" && !ignore_loop {
        return match old_status {
            None => notify_on_startup,
            Some(prev) => prev != "live" && prev != "loop",
        };
    }
    false
}

fn build_http_client() -> reqwest::Client {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(12))
        .user_agent(DEFAULT_UA)
        .build()
        .unwrap_or_else(|_| reqwest::Client::new())
}

async fn ensure_loaded(app: &AppHandle, state: &LiveMonitorState) {
    let mut guard = state.inner.lock().await;
    if guard.config_path.is_none() {
        if let Ok(path) = resolve_config_path(app) {
            let cfg = load_config_from_disk(&path);
            guard.config = cfg;
            guard.config_path = Some(path);
        }
    }
}

async fn build_snapshot(state: &LiveMonitorState) -> MonitorSnapshot {
    let guard = state.inner.lock().await;
    let mut items: Vec<MonitorStreamerView> = guard
        .config
        .streamers
        .iter()
        .map(|s| {
            let st = guard.statuses.get(&s.id);
            MonitorStreamerView {
                id: s.id.clone(),
                platform: s.platform.clone(),
                room_id: s.room_id.clone(),
                alias: s.alias.clone(),
                notify: s.notify,
                status: st
                    .map(|x| x.status.clone())
                    .unwrap_or_else(|| "loading".to_string()),
                title: st.map(|x| x.title.clone()).unwrap_or_default(),
                anchor_name: st.map(|x| x.anchor_name.clone()).unwrap_or_default(),
                avatar: st.map(|x| x.avatar.clone()).unwrap_or_default(),
                cover: st.map(|x| x.cover.clone()).unwrap_or_default(),
                area: st.map(|x| x.area.clone()).unwrap_or_default(),
                viewers: st.map(|x| x.viewers.clone()).unwrap_or_default(),
                room_url: st.map(|x| x.room_url.clone()).unwrap_or_else(|| {
                    match s.platform.as_str() {
                        "bilibili" => format!("https://live.bilibili.com/{}", s.room_id),
                        "douyu" => format!("https://www.douyu.com/{}", s.room_id),
                        "douyin" => format!("https://live.douyin.com/{}", s.room_id),
                        _ => String::new(),
                    }
                }),
                live_since: st.map(|x| x.live_since.clone()).unwrap_or_default(),
                error_msg: st.map(|x| x.error_msg.clone()).unwrap_or_default(),
                checked_at: st.map(|x| x.checked_at).unwrap_or(0.0),
            }
        })
        .collect();

    let rank = |status: &str| match status {
        "live" => 0,
        "loop" => 1,
        "loading" => 2,
        "offline" => 3,
        _ => 4,
    };
    items.sort_by(|a, b| {
        rank(&a.status)
            .cmp(&rank(&b.status))
            .then_with(|| b.notify.cmp(&a.notify))
            .then_with(|| a.platform.cmp(&b.platform))
            .then_with(|| {
                let na = if a.alias.is_empty() { &a.room_id } else { &a.alias };
                let nb = if b.alias.is_empty() { &b.room_id } else { &b.alias };
                na.cmp(nb)
            })
    });

    MonitorSnapshot {
        settings: guard.config.settings.clone(),
        streamers: items,
        is_refreshing: guard.is_refreshing,
        last_refresh_at: guard.last_refresh_at,
        next_refresh_at: guard.next_refresh_at,
        events: guard.events.clone(),
        server_time: now_secs(),
    }
}

async fn apply_fetched_status(
    state: &LiveMonitorState,
    streamer: &MonitoredStreamer,
    st: StreamStatus,
    allow_notify: bool,
) {
    let maybe_toast: Option<(String, String, String, String, String, String)> = {
        let mut guard = state.inner.lock().await;
        let old_status = guard.prev_live_state.get(&streamer.id).cloned();
        guard.statuses.insert(streamer.id.clone(), st.clone());
        if st.status != "error" {
            guard
                .prev_live_state
                .insert(streamer.id.clone(), st.status.clone());
        }

        // 自动回填主播昵称
        if streamer.alias.is_empty() && !st.anchor_name.is_empty() {
            if let Some(target) = guard
                .config
                .streamers
                .iter_mut()
                .find(|x| x.id == streamer.id)
            {
                target.alias = st.anchor_name.clone();
                if let Some(path) = guard.config_path.clone() {
                    let _ = save_config_to_disk(&path, &guard.config);
                }
            }
        }

        let settings = guard.config.settings.clone();
        if allow_notify
            && settings.notify_enabled
            && streamer.notify
            && (st.status == "live" || st.status == "loop")
            && should_notify(
                old_status.as_deref(),
                &st.status,
                settings.ignore_loop,
                settings.notify_on_startup,
            )
        {
            let display_name = if !streamer.alias.is_empty() {
                streamer.alias.clone()
            } else if !st.anchor_name.is_empty() {
                st.anchor_name.clone()
            } else {
                format!("房间 {}", st.room_id)
            };
            let tag = if st.status == "live" {
                "开播啦"
            } else {
                "开始轮播"
            };
            let title = format!("{display_name} {tag}");
            let msg = st.title.clone();
            Some((
                title,
                msg,
                st.room_url.clone(),
                st.platform.clone(),
                st.room_id.clone(),
                st.avatar.clone(),
            ))
        } else {
            None
        }
    };

    if let Some((toast_title, toast_msg, url, platform, room_id, avatar_url)) = maybe_toast {
        let client = build_http_client();
        let avatar_uri = cache_toast_avatar(&client, &platform, &room_id, &avatar_url).await;
        let t_title = toast_title.clone();
        let t_msg = toast_msg.clone();
        let t_url = url.clone();
        let (ok, detail) = tokio::task::spawn_blocking(move || {
            if platform == "bilibili" {
                let danmaku_uri = format!("drift://connect-danmaku?room_id={room_id}");
                let actions = [
                    ("打开直播间", t_url.as_str()),
                    ("接入弹幕", danmaku_uri.as_str()),
                ];
                send_windows_toast_sync(
                    &t_title,
                    &t_msg,
                    &t_url,
                    avatar_uri.as_deref(),
                    &actions,
                )
            } else {
                let actions = [("打开直播间", t_url.as_str())];
                send_windows_toast_sync(
                    &t_title,
                    &t_msg,
                    &t_url,
                    avatar_uri.as_deref(),
                    &actions,
                )
            }
        })
        .await
        .unwrap_or((false, "通知任务异常".to_string()));

        let mut guard = state.inner.lock().await;
        guard.events.insert(
            0,
            MonitorEvent {
                time: Local::now().format("%H:%M:%S").to_string(),
                title: toast_title,
                message: toast_msg,
                url,
                notified: ok,
                detail,
            },
        );
        guard.events.truncate(20);
    }
}

async fn refresh_all_internal(app: &AppHandle, state: &LiveMonitorState) {
    ensure_loaded(app, state).await;

    let (streamers, allow_notify) = {
        let mut guard = state.inner.lock().await;
        if guard.is_refreshing {
            return;
        }
        guard.is_refreshing = true;
        let allow = guard.initialized || guard.config.settings.notify_on_startup;
        (guard.config.streamers.clone(), allow)
    };
    let _ = app.emit("live-monitor:updated", ());

    let client = build_http_client();
    let results: Vec<(MonitoredStreamer, StreamStatus)> = stream::iter(streamers.clone())
        .map(|s| {
            let c = client.clone();
            async move {
                let st = fetch_stream_status(&c, &s.platform, &s.room_id).await;
                (s, st)
            }
        })
        .buffer_unordered(5)
        .collect()
        .await;

    for (streamer, st) in results {
        apply_fetched_status(state, &streamer, st, allow_notify).await;
    }

    let valid_ids: HashSet<String> = streamers.into_iter().map(|s| s.id).collect();
    {
        let mut guard = state.inner.lock().await;
        guard.statuses.retain(|k, _| valid_ids.contains(k));
        guard.prev_live_state.retain(|k, _| valid_ids.contains(k));
        guard.initialized = true;
        guard.is_refreshing = false;
        guard.last_refresh_at = now_secs();
    }
    let _ = app.emit("live-monitor:updated", ());
}

pub fn start_background_monitor(app: AppHandle) {
    start_ipc_server(app.clone());
    let state = app.state::<LiveMonitorState>().inner().clone();
    tauri::async_runtime::spawn(async move {
        loop {
            refresh_all_internal(&app, &state).await;
            let interval = {
                let mut guard = state.inner.lock().await;
                let sec = guard.config.settings.poll_interval.clamp(15, 600);
                guard.next_refresh_at = now_secs() + (sec as f64);
                sec
            };
            let _ = app.emit("live-monitor:updated", ());
            tokio::select! {
                _ = tokio::time::sleep(Duration::from_secs(interval)) => {}
                _ = state.wake.notified() => {}
            }
        }
    });
}

#[tauri::command]
pub async fn live_monitor_get_snapshot(
    app: AppHandle,
    state: State<'_, LiveMonitorState>,
) -> Result<MonitorSnapshot, String> {
    ensure_loaded(&app, state.inner()).await;
    Ok(build_snapshot(state.inner()).await)
}

#[tauri::command]
pub async fn live_monitor_refresh(
    app: AppHandle,
    state: State<'_, LiveMonitorState>,
) -> Result<MonitorSnapshot, String> {
    refresh_all_internal(&app, state.inner()).await;
    Ok(build_snapshot(state.inner()).await)
}

#[tauri::command]
pub async fn live_monitor_add_streamer(
    app: AppHandle,
    state: State<'_, LiveMonitorState>,
    input: String,
    platform: Option<String>,
    alias: Option<String>,
    notify: Option<bool>,
) -> Result<MonitorSnapshot, String> {
    ensure_loaded(&app, state.inner()).await;
    let hint = platform.as_deref().filter(|s| !s.trim().is_empty());
    let (plat, room_id) = parse_room_input(&input, hint)?;

    let new_item = {
        let mut guard = state.inner.lock().await;
        if guard
            .config
            .streamers
            .iter()
            .any(|s| s.platform == plat && s.room_id == room_id)
        {
            return Err("该直播间已经在监控列表中了".to_string());
        }
        let ts = (now_secs() * 1000.0) as u64;
        let item = MonitoredStreamer {
            id: format!("{plat}-{room_id}-{ts}"),
            platform: plat,
            room_id,
            alias: alias.unwrap_or_default().trim().to_string(),
            notify: notify.unwrap_or(true),
        };
        guard.config.streamers.push(item.clone());
        if let Some(path) = guard.config_path.clone() {
            save_config_to_disk(&path, &guard.config)?;
        }
        item
    };

    let client = build_http_client();
    let st = fetch_stream_status(&client, &new_item.platform, &new_item.room_id).await;
    apply_fetched_status(state.inner(), &new_item, st, false).await;
    let _ = app.emit("live-monitor:updated", ());
    Ok(build_snapshot(state.inner()).await)
}

#[tauri::command]
pub async fn live_monitor_update_streamer(
    app: AppHandle,
    state: State<'_, LiveMonitorState>,
    id: String,
    alias: Option<String>,
    notify: Option<bool>,
) -> Result<MonitorSnapshot, String> {
    ensure_loaded(&app, state.inner()).await;
    {
        let mut guard = state.inner.lock().await;
        let Some(target) = guard.config.streamers.iter_mut().find(|s| s.id == id) else {
            return Err("未找到该主播".to_string());
        };
        if let Some(a) = alias {
            target.alias = a.trim().to_string();
        }
        if let Some(n) = notify {
            target.notify = n;
        }
        if let Some(path) = guard.config_path.clone() {
            save_config_to_disk(&path, &guard.config)?;
        }
    }
    let _ = app.emit("live-monitor:updated", ());
    Ok(build_snapshot(state.inner()).await)
}

#[tauri::command]
pub async fn live_monitor_delete_streamer(
    app: AppHandle,
    state: State<'_, LiveMonitorState>,
    id: String,
) -> Result<MonitorSnapshot, String> {
    ensure_loaded(&app, state.inner()).await;
    {
        let mut guard = state.inner.lock().await;
        let before = guard.config.streamers.len();
        guard.config.streamers.retain(|s| s.id != id);
        if guard.config.streamers.len() == before {
            return Err("未找到该主播".to_string());
        }
        guard.statuses.remove(&id);
        guard.prev_live_state.remove(&id);
        if let Some(path) = guard.config_path.clone() {
            save_config_to_disk(&path, &guard.config)?;
        }
    }
    let _ = app.emit("live-monitor:updated", ());
    Ok(build_snapshot(state.inner()).await)
}

#[tauri::command]
pub async fn live_monitor_update_settings(
    app: AppHandle,
    state: State<'_, LiveMonitorState>,
    poll_interval: Option<u64>,
    notify_enabled: Option<bool>,
    ignore_loop: Option<bool>,
    notify_on_startup: Option<bool>,
) -> Result<MonitorSnapshot, String> {
    ensure_loaded(&app, state.inner()).await;
    {
        let mut guard = state.inner.lock().await;
        if let Some(sec) = poll_interval {
            guard.config.settings.poll_interval = sec.clamp(15, 600);
        }
        if let Some(v) = notify_enabled {
            guard.config.settings.notify_enabled = v;
        }
        if let Some(v) = ignore_loop {
            guard.config.settings.ignore_loop = v;
        }
        if let Some(v) = notify_on_startup {
            guard.config.settings.notify_on_startup = v;
        }
        if let Some(path) = guard.config_path.clone() {
            save_config_to_disk(&path, &guard.config)?;
        }
    }
    state.wake.notify_one();
    let _ = app.emit("live-monitor:updated", ());
    Ok(build_snapshot(state.inner()).await)
}

#[tauri::command]
pub async fn live_monitor_test_notify(
    app: AppHandle,
    state: State<'_, LiveMonitorState>,
) -> Result<String, String> {
    ensure_loaded(&app, state.inner()).await;
    let sample = {
        let guard = state.inner.lock().await;
        let picked = guard
            .config
            .streamers
            .iter()
            .find(|s| s.platform == "bilibili")
            .or_else(|| guard.config.streamers.first())
            .cloned();
        picked.map(|s| {
            let st = guard.statuses.get(&s.id).cloned();
            (s, st)
        })
    };

    let (platform, room_id, display_name, room_title, room_url, avatar_url) = match sample {
        Some((s, Some(st))) => {
            let name = if !s.alias.is_empty() {
                s.alias
            } else if !st.anchor_name.is_empty() {
                st.anchor_name
            } else {
                format!("房间 {}", s.room_id)
            };
            let url = if st.room_url.is_empty() {
                format!("https://live.bilibili.com/{}", s.room_id)
            } else {
                st.room_url
            };
            (s.platform, s.room_id, name, st.title, url, st.avatar)
        }
        Some((s, None)) => {
            let client = build_http_client();
            let st = fetch_stream_status(&client, &s.platform, &s.room_id).await;
            let name = if !s.alias.is_empty() {
                s.alias
            } else if !st.anchor_name.is_empty() {
                st.anchor_name
            } else {
                format!("房间 {}", s.room_id)
            };
            let url = if st.room_url.is_empty() {
                format!("https://live.bilibili.com/{}", s.room_id)
            } else {
                st.room_url
            };
            (s.platform, s.room_id, name, st.title, url, st.avatar)
        }
        None => (
            "bilibili".to_string(),
            "6".to_string(),
            "测试主播".to_string(),
            "正在直播中".to_string(),
            "https://live.bilibili.com/6".to_string(),
            String::new(),
        ),
    };

    let client = build_http_client();
    let avatar_uri = cache_toast_avatar(&client, &platform, &room_id, &avatar_url).await;
    let title = format!("{display_name} 开播啦");
    let message = if room_title.is_empty() {
        "正在直播中".to_string()
    } else {
        room_title
    };

    let (ok, msg) = tokio::task::spawn_blocking(move || {
        if platform == "bilibili" {
            let danmaku_uri = format!("drift://connect-danmaku?room_id={room_id}");
            let actions = [
                ("打开直播间", room_url.as_str()),
                ("接入弹幕", danmaku_uri.as_str()),
            ];
            send_windows_toast_sync(
                &title,
                &message,
                &room_url,
                avatar_uri.as_deref(),
                &actions,
            )
        } else {
            let actions = [("打开直播间", room_url.as_str())];
            send_windows_toast_sync(
                &title,
                &message,
                &room_url,
                avatar_uri.as_deref(),
                &actions,
            )
        }
    })
    .await
    .map_err(|e| e.to_string())?;

    if ok {
        Ok(msg)
    } else {
        Err(msg)
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportBilibiliRoom {
    pub room_id: String,
    pub alias: String,
}

#[tauri::command]
pub async fn live_monitor_sync_bilibili_rooms(
    app: AppHandle,
    state: State<'_, LiveMonitorState>,
    rooms: Vec<ImportBilibiliRoom>,
) -> Result<MonitorSnapshot, String> {
    ensure_loaded(&app, state.inner()).await;
    let mut added_any = false;
    {
        let mut guard = state.inner.lock().await;
        let base_ts = (now_secs() * 1000.0) as u64;
        for (idx, r) in rooms.into_iter().enumerate() {
            let rid = r.room_id.trim().to_string();
            if rid.is_empty() {
                continue;
            }
            if guard
                .config
                .streamers
                .iter()
                .any(|s| s.platform == "bilibili" && s.room_id == rid)
            {
                continue;
            }
            guard.config.streamers.push(MonitoredStreamer {
                id: format!("bilibili-{rid}-{}", base_ts + idx as u64),
                platform: "bilibili".to_string(),
                room_id: rid,
                alias: r.alias.trim().to_string(),
                notify: false, // 同步过来的老收藏默认为普通关注，避免突然刷屏通知
            });
            added_any = true;
        }
        if added_any {
            if let Some(path) = guard.config_path.clone() {
                save_config_to_disk(&path, &guard.config)?;
            }
        }
    }
    if added_any {
        refresh_all_internal(&app, state.inner()).await;
    }
    Ok(build_snapshot(state.inner()).await)
}

#[tauri::command]
pub fn live_monitor_open_url(app: AppHandle, url: String) -> Result<(), String> {
    let trimmed = url.trim();
    if !(trimmed.starts_with("https://") || trimmed.starts_with("http://")) {
        return Err("无效的直播间链接".to_string());
    }
    app.opener()
        .open_url(trimmed, None::<&str>)
        .map_err(|e| format!("打开浏览器失败: {e}"))
}
