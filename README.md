# IC-PowerMonitor · 电量监控

Windows 上的外设电量小工具。它常驻系统托盘，把鼠标、键盘、耳机、手柄等设备的电量直接放进任务栏 —— 不用再打开设置翻蓝牙页面。

**开发者**：IceCatcc　**仓库**：https://github.com/IceCatcc/IC-PowerMonitor

---

## 它能做什么

- **任务栏一眼看电量**：面板嵌在任务栏里，单击展开设备浮层，双击打开主界面；右键面板可以打开主界面、设置、立即刷新、隐藏面板或退出。
- **托盘常驻**：托盘图标显示汇总状态，右键菜单可以打开主界面、开关任务栏面板、立即刷新、退出。
- **多台设备一起管**：主界面「设备」页用卡片展示电量和充电状态，支持置顶和按设备单独配置。
- **常见连接方式都覆盖**：USB / 2.4G 接收器的 HID 标准电量、蓝牙 BLE 电池服务、经典蓝牙 HFP；品牌私有协议通过适配器脚本支持。
- **界面可定制**：4 套主题（午夜 / Nord / 赛博 / 纸张），可调轮询间隔、托盘样式与百分比、悬浮提示、任务栏面板对齐/行数/偏移、开机自启、最小化启动、关闭时回到托盘。
- **新设备自己适配**：内置 AI 向导，填一个 OpenAI 兼容接口就能生成 `.rhai` 适配器；不想填 Key 也可以把 Skill 复制给外部 AI 生成。

---

## 开始使用

### 安装

从仓库的 Releases 页面下载安装包（NSIS 或 MSI），双击安装。装好后托盘出现「电量监控」图标，任务栏出现电量面板。

### 日常操作

| 操作 | 效果 |
|---|---|
| 单击任务栏电量面板 | 展开设备浮层 |
| 双击任务栏电量面板 | 打开主界面 |
| 右键任务栏面板 / 托盘图标 | 打开菜单：主界面、设置、刷新、隐藏面板、退出 |

主界面有四个标签页：

- **设备**：所有已发现设备的电量卡片，可置顶、单独配置
- **设置**：轮询间隔、主题、托盘、任务栏面板、开机自启等
- **开发者**：AI 接入配置、适配器生成向导、外部 Agent Skill、HID 协议调试
- **关于**：架构说明、已注册数据源、设备类型、开发者信息

---

## 设备支持

| 来源 | 覆盖 |
|---|---|
| HID 通用电量 | 标准 Usage Page `0x06` / Usage `0x20` 的 Feature Report |
| 蓝牙 BLE GATT | 标准 Battery Service `0x180F` / `0x2A19` |
| 经典蓝牙 HFP | 读取 Windows 设备属性，与「设置 → 蓝牙和设备」同源 |
| 适配器脚本 | 品牌私有协议，以 `.rhai` 单文件随包分发 |

内置适配器：

| 适配器 | 覆盖 |
|---|---|
| `atk_vxe.rhai` | ATK / VXE / VGN 无线鼠标、键盘（三种通道自动分流） |
| `sony_inzone.rhai` | Sony INZONE 系列耳机（USB 接收器 vendor 通道） |

支持的设备类型包括鼠标、键盘、耳机、手柄、音箱和触控笔。

---

## 让你的设备也能显示电量

### 1. 先探测（不用装主程序）

`tools/adapter_probe.exe` 是一个几 MB 的免安装小工具，可以单独运行：

```powershell
adapter_probe.exe --devices    # 列出所有 HID 接口
adapter_probe.exe --ai-probe   # 按物理设备合并后的探测数据，适合交给 AI
adapter_probe.exe --ble        # 查看 BLE 设备 GATT 服务树
```

### 2. 用 AI 生成适配器

在主界面「开发者」页：

1. 点「配置 AI」，填写 OpenAI 兼容接口的 base URL、API Key 和模型名（Key 只保存在本机）
2. 用「适配器生成向导」采集设备信息，让 AI 生成 `.rhai` 脚本
3. 检查读数后应用到适配器目录

如果不想填 API Key，可以在同一页复制或下载 Skill，交给 WorkBuddy / Claude Code / Cursor 等外部 AI 完成同样的流程。

### 3. 手动放脚本

把写好的 `.rhai` 文件放到：

```text
%APPDATA%\com.zn.powermonitor\adapters\
```

也可以放在程序安装目录下的 `adapters\` 文件夹。脚本变化后 **10 秒内自动生效**，不需要重启程序。

脚本是纯文本单文件，可以直接发给别人复用。已有脚本也能扩展：在头部匹配字段里追加 VID / PID，在 `read(dev)` 里按 `dev.vid` / `dev.pid` / `dev.usage_page` 加分支即可覆盖同一品牌的新产品线。

---

## 常见问题

**设备读不到电量？**
先用 `adapter_probe.exe --devices` / `--ai-probe` 看设备有没有暴露 HID 接口。标准 BLE 和经典蓝牙 HFP 已内置覆盖；只有私有协议才需要写适配器脚本。

**改了协议要重装主程序吗？**
不用。改 `.rhai` 脚本即可，10 秒内自动生效。

**脚本放哪会被加载？**
程序目录下的 `adapters\`、程序目录本身，以及 `%APPDATA%\com.zn.powermonitor\adapters\`。开发调试时还可以用 `POWER_MONITOR_ADAPTERS` 环境变量指定目录。

---

## 从源码构建

需要 Node.js、Rust 工具链（cargo）和 Windows 环境。

```bash
npm install
npm run dev:app      # 开发模式：前端 + Tauri 桌面窗口
npm run build:app    # 生产构建：生成安装包
```

只想跑前端：

```bash
npm run dev          # Vite 开发服务器
npm run build        # 前端生产构建
```

构建独立的适配器探测工具：

```bash
cd src-tauri
cargo build --release --bin adapter_probe
```

产物位置：

- 安装包：`src-tauri/target/release/bundle/{nsis,msi}/`
- 探测工具：`src-tauri/target/release/adapter_probe.exe`

---

## 文档

| 文档 | 内容 |
|---|---|
| [给 AI 的适配器开发任务书](docs/ADAPTER_SCRIPTS.md) | 用户 + AI 配合做适配器的流程与验收标准 |
| [新增设备适配器](docs/ADDING_ADAPTERS.md) | 适配器接口、仲裁规则、调试方式 |
| [ATK 协议笔记](docs/atk-protocol.md) | ATK / VXE 私有 HID 协议的逆向记录 |

关于页面里也列出了架构说明、已注册数据源和设备类型支持。
