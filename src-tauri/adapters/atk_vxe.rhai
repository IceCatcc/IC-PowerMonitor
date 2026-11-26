// @id = "atk.vxe.rhai"
// @name = "ATK / VXE 私有协议（rhai版）"
// @priority = 250
// @match_vid = 0x373B, 0x3554
// @prefer_len = 17
//
// ATK / VXE / VGN 无线外设 —— 从 providers/atk.rs 迁移过来的等价实现。
// 用于验证「用户自己生成适配器脚本」这条路径是否成立。
//
// 协议来源（公开逆向，MIT）：
//   https://github.com/Fan4Metal/ATK_tray
//   https://github.com/yszyszysz233/2.4G-battery-viewer
//
// 三条通道：
//   0xFF02  nordic52  17 字节，`08 04 … 49`，可用 [5] / 电量 [6] / 电压 [8..9] / 链路 [7]
//   0xFF05  nordic54  17 字节，`08 72 02 00 01 00 <sub> 01 <sum>`，应答 [7]
//   0xFF60  键盘 raw HID 33 字节，`00 02 96 <cmd>`，应答 [4] 电量 / [5] 充电 / [6] 链路

// 常量用零参函数表达：Rhai 的顶层 const 只在脚本顶层求值时进入作用域，
// 通过宿主 call_fn 调用的函数看不到它。
fn REPORT_ID() { 0x08 }
fn CMD52_BATTERY() { 0x04 }
fn CMD54_READ() { 0x72 }
fn SUB54_BATTERY() { 0x07 }
fn SUB54_CHARGING() { 0x0F }
fn KBD_USAGE_PAGE() { 0xFF60 }
fn KBD_CMD_BATTERY() { 0x24 }
fn KBD_CMD_STATUS() { 0x26 }

// ---------- 入口 ----------

fn read(dev) {
    let h = hid_open(dev.address);
    if h == 0 {
        return ();
    }

    let result = ();
    let up = dev.usage_page;

    if up == 0xFF05 {
        result = read_nordic54(h);
    } else if up == 0xFF02 {
        result = read_nordic52(h, dev);
    } else if up == KBD_USAGE_PAGE() {
        result = read_keyboard(h, dev);
    } else {
        result = read_nordic52(h, dev);
        if type_of(result) == "()" {
            result = read_nordic54(h);
        }
    }

    hid_close(h);
    result
}

// ---------- nordic52（0xFF02） ----------

fn read_nordic52(h, dev) {
    // 设备刚唤醒时第一包容易丢，先原地重试一次
    for i in 0..2 {
        let r = query52(h, dev);
        if type_of(r) != "()" {
            return r;
        }
        hid_sleep(90);
    }

    // 还不行就按网页驱动顺序补一次握手：0x10 → 0x12 → 0x03
    for cmd in [0x10, 0x12, 0x03] {
        let pkt = zeros(17);
        pkt[0] = REPORT_ID();
        pkt[1] = cmd;
        pkt[16] = (0x55 - REPORT_ID() - cmd) & 0xFF;
        hid_write(h, pkt);
        hid_sleep(50);
        hid_read(h, 17, 60);
    }

    query52(h, dev)
}

fn query52(h, dev) {
    let pkt = zeros(17);
    pkt[0] = REPORT_ID();
    pkt[1] = CMD52_BATTERY();
    pkt[16] = (0x55 - REPORT_ID() - CMD52_BATTERY()) & 0xFF;

    if !hid_write(h, pkt) {
        return ();
    }
    hid_sleep(60);

    // 900ms 窗口，每次读等 150ms
    for i in 0..6 {
        let res = hid_read(h, 17, 150);
        if res.len() != 17 || res[0] != REPORT_ID() || res[1] != CMD52_BATTERY() {
            continue;
        }
        if sum_bytes(res, 0) % 256 != 0x55 {
            continue;
        }

        let level = res[6];
        if level > 100 {
            continue;
        }

        let mv = (res[8] << 8) | res[9];
        // [7] 是链路标志：非 0 = 插线，0 = 2.4G
        if res[7] != 0 {
            hid_note_link(dev.vid, dev.pid, "usb");
        } else {
            hid_note_link(dev.vid, dev.pid, "2.4g");
        }

        let out = #{ level: level, charging: res[7] != 0 };
        if mv >= 100 && mv <= 4400 {
            out.voltage = mv;
        }
        return out;
    }

    ()
}

// ---------- nordic54（0xFF05） ----------

fn read_nordic54(h) {
    let level = query54(h, SUB54_BATTERY());
    if type_of(level) == "()" || level == 0 {
        return ();
    }

    let charging = query54(h, SUB54_CHARGING());
    if type_of(charging) == "()" {
        return #{ level: level };
    }
    #{ level: level, charging: charging != 0 }
}

fn query54(h, sub) {
    let pkt = zeros(17);
    pkt[0] = REPORT_ID();
    pkt[2] = CMD54_READ();
    pkt[3] = 0x02;
    pkt[5] = 0x01;
    pkt[6] = sub;
    pkt[7] = 0x01;
    pkt[1] = sum_bytes(pkt, 2) & 0xFF;

    if !hid_write(h, pkt) {
        return ();
    }
    hid_sleep(60);

    // 700ms 窗口
    for i in 0..5 {
        let res = hid_read(h, 17, 150);
        if res.len() < 8 || res[0] != REPORT_ID() {
            continue;
        }
        // 0x73 是异步推送，跳过
        if res[1] == 0x73 || res[5] != sub {
            continue;
        }
        // 非 0 = 睡眠 / 忙
        if res[2] != 0 {
            return ();
        }
        return res[7];
    }

    ()
}

// ---------- 键盘 raw HID（0xFF60） ----------

fn read_keyboard(h, dev) {
    let reply = query_keyboard(h, KBD_CMD_BATTERY());
    if type_of(reply) == "()" {
        return ();
    }

    let level = reply[4];
    if level > 100 {
        return ();
    }

    let out = #{ level: level };
    if reply.len() > 5 {
        out.charging = reply[5] != 0;
    }

    let status = query_keyboard(h, KBD_CMD_STATUS());
    if type_of(status) != "()" && status.len() > 6 {
        // [6]：1 = 2.4G 链路，0 = 插线
        if status[6] == 1 {
            hid_note_link(dev.vid, dev.pid, "2.4g");
        } else {
            hid_note_link(dev.vid, dev.pid, "usb");
        }
    }

    out
}

fn query_keyboard(h, cmd) {
    let report = zeros(33);
    report[1] = 0x02;
    report[2] = 0x96;
    report[3] = cmd;

    // 清掉上一次残留（只取一帧，避免把按键报文读光）
    hid_read(h, 33, 20);
    if !hid_write(h, report) {
        return ();
    }
    hid_sleep(40);

    // 600ms 窗口
    for i in 0..4 {
        let res = hid_read(h, 33, 180);
        if res.len() < 5 || res[1] != 0x02 || res[2] != 0x96 || res[3] != cmd {
            continue;
        }
        return res;
    }

    ()
}

// ---------- 工具 ----------

fn zeros(n) {
    let v = [];
    for i in 0..n {
        v.push(0);
    }
    v
}

fn sum_bytes(arr, from) {
    let s = 0;
    for i in from..arr.len() {
        s += arr[i];
    }
    s
}

// ---------- 设备能力（元数据先行，下发协议后续接入） ----------
//
// 宿主在设备卡片右键时调用 capabilities(dev)，按这里声明的字段动态生成设置面板：
//   slider: #{ id, label, kind: "slider", min, max, step, "default", unit }
//   select: #{ id, label, kind: "select", "default", options: [[value, "label"], ...] }
// 注意：`default` 是 Rhai 保留关键字，作 map key 必须写成字符串 "default"，
// 否则整个脚本编译失败、被静默跳过（表现就是设备完全不加载这个适配器）。
// 用户改值后宿主调用 apply(dev, cap_id, value)；这里暂未接私有下发命令，
// 返回 false 表示只落盘、不下发，协议打通后在这里补 hid_write 序列。

fn capabilities(dev) {
    if dev.kind == "mouse" {
        return [
            #{
                id: "dpi",
                label: "鼠标 DPI",
                kind: "slider",
                min: 400,
                max: 26000,
                step: 50,
                "default": 1600,
                unit: "DPI"
            },
            #{
                id: "polling_rate",
                label: "回报率",
                kind: "select",
                "default": 1000,
                options: [
                    [125, "125Hz"],
                    [250, "250Hz"],
                    [500, "500Hz"],
                    [1000, "1000Hz"],
                    [2000, "2kHz"],
                    [4000, "4kHz"],
                    [8000, "8kHz"]
                ]
            }
        ];
    }

    if dev.kind == "keyboard" {
        return [
            #{
                id: "polling_rate",
                label: "键盘回报率",
                kind: "select",
                "default": 1000,
                options: [
                    [125, "125Hz"],
                    [250, "250Hz"],
                    [500, "500Hz"],
                    [1000, "1000Hz"]
                ]
            }
        ];
    }

    []
}

fn apply(dev, cap, value) {
    // TODO: 私有下发命令（改 DPI / 回报率），打通后返回 true
    false
}
