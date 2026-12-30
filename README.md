<p align="center">
  <img src="drift/public/icon.png" width="76" height="76" alt="Drift 应用图标" />
</p>

<h1 align="center">Drift · 三平台开播监控定制版</h1>

<p align="center">
  <a href="https://github.com/Ditto521/Drift/releases"><img alt="Releases" src="https://img.shields.io/badge/Releases-Ditto521%2FDrift-0d9488?style=plastic&amp;logo=github&amp;logoColor=white" /></a>
  <a href="LICENSE"><img alt="MIT 许可证" src="https://img.shields.io/badge/license-MIT-0077a8?style=plastic" /></a>
  <a href="#下载安装"><img alt="Windows x64" src="https://img.shields.io/badge/Windows-x64-0078d4?style=plastic" /></a>
  <a href="https://github.com/proudzhao/Drift"><img alt="Forked from proudzhao/Drift" src="https://img.shields.io/badge/Upstream-proudzhao%2FDrift%20v1.3.5-222222?style=plastic&amp;logo=github&amp;logoColor=white" /></a>
</p>

<p align="center">
  <strong>悬浮于桌面，不打扰专注，开播第一时间提醒。</strong><br />
  基于 <a href="https://github.com/proudzhao/Drift">proudzhao/Drift</a>（v1.3.5）二次定制：整合 <strong>B站 / 斗鱼 / 抖音</strong> 三平台开播监控与桌面双按钮通知，并保留固定弹幕显示区域记忆。
</p>

<p align="center">
  <strong><a href="#改版特性">改版特性</a> · <a href="#下载安装">下载安装</a> · <a href="#使用说明">使用说明</a> · <a href="#快捷键">快捷键</a> · <a href="#本地开发与构建">本地构建</a></strong>
</p>

---

## 改版特性

本仓库在原版 Drift `v1.3.5`（含 Drift Mist 雾青主题、纵向弹幕重构、渲染调度优化与性能面板、独立悬浮编辑模式、外观与高亮重构、Windows 窗口布局启动防闪退）的基础上做了如下定制：

### 新增与优化
* **三平台聚合开播监控（B站 / 斗鱼 / 抖音）**
  * 原生 Rust 后台定时并发轮询，免登录即可获取开播状态、主播头像、标题、分区与人气。
  * 自动识别并默认忽略 **B站与斗鱼的轮播/放录像**，仅在真开播时提醒。
  * 添加主播时直接粘贴三平台任意网页直播间链接，自动识别平台与房间号。
* **统一「直播间」页 + 「⭐ 特别关注」分级展示**
  * 将原版 B站弹幕连接台与三平台关注列表二合一，避免维护两份名单（支持一键同步原版 B站收藏）。
  * 每个主播提供 **「⭐ 特别关注」** 开关：开启后开播自动弹出系统桌面通知；关闭则静默展示状态，不打扰。
  * **高效率封面分级**：仅 **「⭐ 特别关注且正在直播」** 的主播置顶展示高清封面卡片；普通开播、轮播及未开播主播全部以高密度紧凑无封面列表展示，一屏快速扫览。
  * 统一极简交互：点击主播头像（或封面）即可在浏览器打开直播间；B站主播卡片支持一键 **「接入弹幕 / 断开弹幕」**。
* **精致 Windows 原生桌面通知 + B站双按钮自选**
  * 自动本地缓存并显示 **圆形主播头像**，文案精简为「`主播名 开播啦` + 直播间标题」。
  * **B站主播开播通知**底部提供双按钮：**「打开直播间」** 与 **「接入弹幕」**（通过用户级 `drift://` 协议 + 本地回环 IPC 静默唤醒 Drift 直接连上悬浮弹幕，不弹多余空白页）。
  * **斗鱼 / 抖音主播开播通知**提供 **「打开直播间」** 按钮，点击直达直播间。
* **固定显示区域记忆**
  * 首次拖好弹幕区域并点击「完成」固定后，后续每次启动软件都会**直接以固定区域 + 鼠标穿透显示模式运行**，无需每次重新确认区域。

### 按需精简项
* 移除了 Chrome 扩展、侧边栏「视频弹幕」页与「关于/自动更新提示」弹窗；
* 关闭了全屏上舰动画特效（`GuardVoyage`），保持弹幕界面清爽专注。

---

## 下载安装

前往本仓库的 **[Releases](https://github.com/Ditto521/Drift/releases)** 页面下载（Windows x64）：

* **`Drift-setup.exe`**（推荐）：标准安装程序，自动创建快捷方式并支持系统卸载。
* **`Drift.msi`**：标准 Windows Installer 安装包。
* **`Drift.exe`**：单文件免安装版，放到任意目录双击即可运行。

> 若 Windows SmartScreen 提示“无法识别的应用”，确认文件来自本仓库 Releases 后点击「更多信息 → 仍要运行」即可。

---

## 使用说明

1. **固定弹幕显示区域**：首次启动时拖动并缩放弹幕窗口到合适位置，点击「完成」固定。之后每次打开软件会自动记住该区域并直接进入鼠标穿透模式。
2. **添加三平台主播**：打开设置窗口 → **「直播间」** → 粘贴 B站 / 斗鱼 / 抖音 直播间网址，按需勾选 **「⭐ 特别关注」** 并点击添加。
3. **连接 B站悬浮弹幕**：
   * 在上方「悬浮弹幕连接」输入任意 B站房间号直连（最多支持 5 路合流）；
   * 或直接在下方 B站主播卡片点击 **「接入弹幕」**；
   * 或在收到 B站开播桌面通知时，直接点击通知底部的 **「接入弹幕」** 按钮。
4. **测试通知**：在「直播间」页点击 **「测试通知」**，即可使用列表中的真实主播头像与标题预览双按钮弹窗效果。

---

## 快捷键

| 功能 | Windows 默认快捷键 |
| --- | --- |
| 切换编辑模式（调整显示区域） | `Ctrl + Alt + K` |
| 显示 / 隐藏弹幕悬浮窗口 | `Ctrl + Alt + J` |
| 打开发送弹幕窗口（需先登录 B站） | `Ctrl + Alt + Enter` |

所有快捷键均可在「设置 → 快捷键」中自定义。

---

## 本地开发与构建

环境要求：Node.js 20+、Rust 工具链（`cargo`）、Windows WebView2 Runtime。

```powershell
cd drift
npm ci
# 开发模式运行
npm run tauri dev
# 打包 Windows 安装包 (.exe / .msi)
npm run tauri build
```

---

## 致谢与许可

* 本项目 Fork 自 **[proudzhao/Drift](https://github.com/proudzhao/Drift)**，感谢原作者开源如此优秀的桌面弹幕工具。
* 本项目遵循原仓库的 **[MIT License](LICENSE)** 开源许可协议。
