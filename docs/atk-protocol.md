# ATK / VXE 电量协议调研记录

> 状态：**未打通**。8K NANO 接收器（VID 373B）拒绝普通 Win32 HID 写入，仅在 WebHID / 官方软件下应答。

## 测试设备

| 设备 | VID:PID | 接口 | 结论 |
|---|---|---|---|
| Wireless mouse 8k NANO dongle-L | 373B:11FD | col05 (17B in/out)、col07 (49B, rid 0x09) | 不应答 |
| ATK A98 Pro | 373B:1152 | mi_03 (33B)、mi_04 (65B) | 只回固定状态包 |

`11FD` 接口全貌（`HidP_GetCaps` 读到的 in/out 字节长度，含 report id）：

```
col01  8 / 0
col02  8 / 0
col03  3 / 0
col04  2 / 0
col05 17 / 17   ← 唯一可写且与协议匹配
col06  0 / 0  (feature 8B)
col07 49 / 49   ← report id 是 0x09，不是 0x08
```

## 校验和

```
checksum = (0x55 - (0x08 + sum(payload[0..14]))) & 0xFF
```

`0x08` 是 report id。用网页驱动抓到的三帧验证：

| 命令 | 末字节 | 验算 |
|---|---|---|
| 0x10 | 0x3D | 0x55 - (0x08+0x10) = 0x3D ✓ |
| 0x04 | 0x49 | 0x55 - (0x08+0x04) = 0x49 ✓ |
| 0x1D | 0x30 | 0x55 - (0x08+0x1D) = 0x30 ✓ |

## 帧格式（17 字节通道）

`report id 0x08` 打头，随后 15 字节 payload，末字节是校验和。

```
wire[0]    = 0x08             report id
wire[1]    = 命令
wire[2..15]= 参数
wire[16]   = checksum
```

## 命令表（来自网页驱动抓包）

网页驱动连上后按以下顺序发送：

```
TX[8] 10 00...            读 CID/MID
TX[8] 12 00...            未知
TX[8] 03 00...            状态
TX[8] 01 00 00 00 08 xx xx xx xx    带 4 字节 challenge 的认证
TX[8] 04 00...            读电量
TX[8] 1d 00...            未知
TX[8] 08 ...              写配置（DPI/回报率等）
```

## 已知的唯一一次成功应答

15:30 前后（设备刚被唤醒时）曾收到：

```
发送 08 03 00 00 00 00 00 00 00 00 00 00 00 00 00 00 4A
应答 08 03 00 00 00 01 00 35 84 DA 00 00 00 00 00 00 B6
                    │        │  └──┬── 0x84DA = 34010
                    │        └ 0x35 = 53
                    └ 0x01         sum % 256 = 0x55 ✓ 校验通过
```

按 `nordic52` 偏移解读是 `level=[6]=0`、`voltage=[8..9]`，与 ATK Hub 显示的 80% 不符，故不可采信。

## 尝试过且失败的方案

| 方案 | 结果 |
|---|---|
| `cmd 0x04`（nordic52 标准读电量） | 超时 |
| 回放网页驱动握手 `10→12→03→01+challenge→04` | 超时 |
| `WriteFile` 与 `HidD_SetOutputReport` 两种下发 | 均超时 |
| 写 col05、从 col07/col01/col02 交叉读 | 无数据 |
| col07 用 report id `0x09` 发 Report8 / Bitmouse 布局 | 超时 |
| 64 字节 Bitmouse 帧 | 本机无 64B output 接口 |
| 键盘 `mi_04` 65B 通道 | 只回固定包 `00 0F 01 01 11`，写入多失败 |

## 结论

1. 命令行、校验和、帧布局**全部与网页驱动一致**，不存在协议理解错误。
2. 同样的字节，网页驱动（Chrome WebHID）能读到电量，我们的 Win32 HID 写入无应答。
3. 打开方式差异（WebHID 的 SET_REPORT 时序 / 独占访问 / pending read 队列）是唯一剩下的变量。
4. ATK-Pulse 作者把 8K NANO 归为 `nano_ff05 / pending_capture`，同样未打通。

## 参考

- [ATK-Pulse](https://github.com/liaman-li/ATK-Pulse) — nordic52 / nordic54 / nearlink codec，GPL-3.0
- [OpenMouse / universal-mouse-drivers](https://github.com/skullboypl/universal-mouse-drivers) — `Report8`、`Bitmouse` 协议，AGPL-3.0
- [ATK_tray](https://github.com/Fan4Metal/ATK_tray) — 17 字节协议早期实现，MIT
- [2.4G-battery-viewer](https://github.com/yszyszsz233/2.4G-battery-viewer) — 64 字节协议
- 网页驱动：`https://v3-hub.atkgear.com/`（协议在懒加载 chunk 里，需运行时 hook 抓包）

## 下一步可选

1. **USBPcap + Wireshark** 抓 USB 层，绕开 HID 栈，看真实端点与应答（最彻底）
2. 让 ATK Hub 常驻并由本应用读取它的 UI 数据（不现实）
3. 接受现状：ATK 设备显示 `--`，代码保留接口，等固件或社区更新

## 修正（对照 ATK-Pulse 源码）

之前的解析有两处错误：

| 项 | 错误 | 正确 |
|---|---|---|
| nordic54 电量偏移 | `[6]` | **`[7]`**（`[6]` 是 cmdLen） |
| 电量 0 的处理 | 当正常值 | 判为硬件睡眠 |

**读电量**（nordic54）：

```
发送 08 7D 72 02 00 01 07 01
应答 [0]=08 [1]≠0x73 [2]=status [5]=0x07 [6]=cmdLen [7]=百分比
     status 0=正常，1/2=睡眠/忙
```

**读充电**（同族，子命令换 0x0F）：

```
发送 08 7D 72 02 00 01 0F 01
应答 [5]=0x0F 且 [7]≠0 表示正在充电
```

nordic52 的 `[7]` 是链路标志（1=有线），OpenMouse 视为充电，ATK-Pulse 认为不可靠 —— 当前按 OpenMouse 处理。

## 踩过的坑（性能/稳定性）

1. **overlapped 读超时后必须 `CancelIoEx`**。不取消的话，每次轮询都会在句柄上留一个未决读，8K 接收器（无线时 8kHz 数据流）会被拖慢，表现为鼠标指针一跳一跳，严重时进程闪退。
2. **认证设备后不要再让通用 provider 重试**。`claims()` 返回 true 后跳过其他协议，否则设备睡眠时每次轮询会多一次 open/read。
3. **有线连接时鼠标本体与接收器会同时枚举**。判断规则：产品名含 dongle/receiver/2.4g/nano 视为接收器；存在直连设备时隐藏接收器。

## 键盘（ATK A98 Pro，373B:1152）

键盘不走鼠标那套 17 字节协议，它暴露的是两条厂商通道：

| 通道 | usage | 长度 | 用途 |
|---|---|---|---|
| `mi_03` | `0xFF60/0x0061` | 33 | **读写状态（可用）** |
| `mi_04` | `0xFF59/0x0061` | 65 | 只回固定包 `00 0F 01 01 11`，无命令响应 |

读电量（33 字节，report id 0）：

```
发送 00 02 96 26 00 …（33 字节，report id=0）
应答 00 02 96 26 00 00 01 25 …
                  │  │  │  └ 电量 0x25 = 37%
                  │  │  └ 链路 1=2.4G / 0=插线
                  │  └ 
                  └ 命令回显
```

要点：

- 命令号是 `payload[3]`，`0x26`（`0x27` 返回同一份数据，做备用）
- 应答前 4 字节是**原样回显**，据此匹配回复，不会与按键报文混淆
- 探索到的其它命令：`0x21` 返回 DPI 类数据（`03 f5` = 1013 DPI）、`0x24` 返回单字节、`0x25` 返回 `00 01`
- `0x31..0xFF` 全部只回显、无数据

**连接方式判定**：不能用产品名（键盘无线时名字就是 `ATK A98 Pro`，插线后一样）。
改为读一次状态帧，用应答的 `[6]` 判断：`1` = 2.4G，`0` = 插线，结果缓存到 `LINK_HINT`，
下次 `enumerate` 直接用；设备休眠读不到时沿用缓存，界面不会来回跳。

鼠标侧同理：nordic52 应答的 `[7]` 非 0 表示插线，0 表示 2.4G（ATK-Pulse 已确认此语义）。
