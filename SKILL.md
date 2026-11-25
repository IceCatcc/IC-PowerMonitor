# Skill：给 PowerMonitor 写设备电量适配器

> 供 AI agent（WorkBuddy / Claude Code / Cursor 等）使用。
> 用户说「我的鼠标/键盘/耳机读不到电量，帮我做个适配器」时，按本流程执行。
>
> 接口规范全文见仓库 `docs/ADAPTER_SCRIPTS.md`；本文件是执行流程。

## 你需要的工具

只需要一个独立 exe：`adapter_probe.exe`（约 3 MB，免安装，来源任选其一）：

- 仓库 `tools/adapter_probe.exe`
- 或 `cd src-tauri && cargo build --release --bin adapter_probe`

用户**不需要安装 PowerMonitor 主程序**也能完成全流程；
已安装的用户，脚本落盘后 10 秒内自动生效（目录热重载）。

## 流程

### 1. 探测

```bash
adapter_probe --ai-probe       # 主程序同款探测 JSON：设备已按 VID:PID 合并，通道在 channels 里
adapter_probe --devices        # 逐接口原始表（vid/pid/usagePage/inLen/outLen）
adapter_probe --ble            # BLE 设备 GATT 服务树
adapter_probe --json           # 任意模式加 --json 输出机器可读结果
```

优先用 `--ai-probe`：数据结构与内置 AI 完全一致。同一物理设备只出现一条，
它的多个 HID 接口列在 `channels` 里 —— 通道由你判断，不要让用户选。

按 `docs/ADAPTER_SCRIPTS.md` 的「蓝牙设备怎么处理」分诊：
标准 BLE（180f/2a19）和经典蓝牙 HFP 都已内置覆盖，不需要写脚本。
只有 HID 私有协议和 BLE 私有 GATT 需要适配器。

### 2. 写脚本

按 `docs/ADAPTER_SCRIPTS.md` 的接口规范写 `.rhai`（元数据头 + `fn read(dev)`）。
要点：

- 只实现 `read(dev)`；枚举/认领由宿主完成
- Rhai 顶层 `const` 不可用，用零参函数：`fn REPORT_ID() { 0x08 }`
- HID 走 `hid_open/hid_write/hid_read`；BLE 走 `ble_read/ble_write`（`@source = "ble"`）
- 校验和、重试、量程换算的坑都在规范附录 E

### 3. 试运行

```bash
adapter_probe --dir <脚本所在目录>            # 试运行 + 读数
adapter_probe --dir . --watch 3              # 持续观察充电/休眠行为
```

### 4. 落盘

- 已装主程序 → 复制到 `%LOCALAPPDATA%\PowerMonitor\adapters\`
- 未安装 → 留在 `adapter_probe.exe` 旁边即可使用

程序运行中时，落盘 10 秒内自动热重载。

### 5. 验收（不可跳过）

按任务书四项检查，**必须让用户确认读数正确**才算完成：

1. 电量数值与用户看到的真实值差 ≤ 5%
2. 插拔充电线，`--watch` 里 charging 翻转
3. 静置 5 分钟读数不跳变（保持或 `--`）
4. `--watch` 连续 30 秒无报错无卡死

## 输出

完成后给用户：

- `.rhai` 文件路径 + 放置位置说明
- 四项验收的实测记录
- 若协议来自公开逆向，附资料链接；鼓励用户把脚本回传给上游合并
