# 电量监控 PowerMonitor

Windows 任务栏外设电量监控。常驻托盘，鼠标 / 键盘 / 耳机 / 手柄的电量一眼可见。

---

## 两条路径，按你的情况选

### A. 我只想知道自己的设备能不能读电量

**不用装任何东西。**

下载 `adapter_probe.exe`（约 3 MB，免安装，只有这一个文件），放到任意文件夹，双击运行：

```
adapter_probe.exe --devices
```

它会列出这台机器上所有 HID 接口。把输出发给你常用的 AI，配合
[给 AI 的适配器开发任务书](docs/ADAPTER_SCRIPTS.md)，它就能带你摸出你设备的协议，
写出一个 `.rhai` 适配器，并验证读数是否正确。

全程不需要编译、不需要装驱动、不需要装了主程序。

### B. 我要用这个工具

下载安装包（NSIS 或 MSI），双击安装。安装完托盘会出现图标。

---

## 内置支持

通用协议写在程序里：

| 来源 | 覆盖 |
|---|---|
| HID 通用电量 | 标准 Usage Page 0x06 / Usage 0x20 的 Feature Report |
| 蓝牙 BLE GATT | 标准 Battery Service 0x180F / 0x2A19 |
| 经典蓝牙 HFP | 读 Windows 设备属性，与「设置 → 蓝牙和设备」同源（HFP 栈解析 `AT+IPHONEACCEV`） |

品牌私有协议不再编进程序，全部以脚本形式随包分发（`adapters/` 目录）：

| 适配器 | 覆盖 |
|---|---|
| `atk_vxe.rhai` | ATK / VXE / VGN 无线鼠标、键盘（三种通道自动分流） |
| `sony_inzone.rhai` | Sony INZONE 系列耳机（USB 接收器 vendor 通道） |

脚本支持两种数据来源：`@source = "hid"`（USB / 2.4G 接收器）和
`@source = "ble"`（蓝牙低功耗 GATT，可读厂商私有服务）。这样改协议、加设备都不用重新编译主程序。

## 加一个自己的设备

1. 按 [任务书](docs/ADAPTER_SCRIPTS.md) 让 AI 生成 `.rhai` 脚本
2. 放进 `%LOCALAPPDATA%\PowerMonitor\adapters\`
3. 重启程序

脚本是纯文本单文件，也可以直接发出来给其他人用。

---

## 文档

| 文档 | 内容 |
|---|---|
| [给 AI 的适配器开发任务书](docs/ADAPTER_SCRIPTS.md) | 用户 + AI 配合做适配器的完整流程与验收标准 |
| [新增设备适配器](docs/ADDING_ADAPTERS.md) | 内置适配器的 Rust 接口、仲裁规则、调试方式 |
| [ATK 协议笔记](docs/atk-protocol.md) | ATK / VXE 私有 HID 协议的逆向记录 |

---

## 从源码构建

```bash
npm install
npm run tauri build              # 安装包
cd src-tauri
cargo build --release --bin adapter_probe   # 适配器工具箱
```

产物：

- 安装包：`src-tauri/target/release/bundle/{nsis,msi}/`
- 工具箱：`src-tauri/target/release/adapter_probe.exe`
