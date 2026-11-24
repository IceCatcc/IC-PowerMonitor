// @id = "sony.inzone.script"
// @name = "Sony INZONE 接收器（脚本版）"
// @priority = 190
// @match_vid = 0x054C
// @match_usage_page = 0xFF04
// @prefer_len = 64
// @kind = "headset"
// @transport = "2.4g"
//
// Sony INZONE 耳机（USB 接收器的 vendor HID 通道）。
// 协议来自 OpenInzone 的公开逆向记录。
//
// 报文结构（64 字节）：
//   [0]=0x02 report id   [1]=payload 长度   [2..]=payload
//   payload: 01 00 FC <len> 96 C3 <addr> <event> <type> <tid lo> <tid hi> <cksum>
//   电量：event 0x04、GET(0x01)，耳机回 RET(0x10)
//   应答 param: [status, percent]，0xFF 表示该路不报告

fn read(dev) {
    let h = hid_open(dev.address);
    if h == 0 {
        return ();
    }

    let out = ();
    // 分别寻址耳机(0x41) 与接收器(0x21)：头戴机型有时只在收发器上应答
    for addr in [0x41, 0x21] {
        let r = query(h, 0x04, 1, addr);
        if type_of(r) != "()" {
            out = r;
            break;
        }
    }

    hid_close(h);
    out
}

fn query(h, event, tid, addr) {
    let report = zeros(64);
    report[0] = 0x02;   // report id
    report[1] = 12;     // payload 长度
    report[2] = 0x01;   // 命令
    report[3] = 0x00;   // opcode 0xFC00 (LE)
    report[4] = 0xFC;
    report[5] = 8;      // 8 + param 长度
    report[6] = 0x96;   // key id 0xC396
    report[7] = 0xC3;
    report[8] = addr;
    report[9] = event;
    report[10] = 0x01;  // TYPE_GET
    report[11] = tid & 0xFF;
    report[12] = (tid >> 8) & 0xFF;
    // 校验和覆盖 key id 到 tid 高位
    report[13] = sum_range(report, 6, 13) & 0xFF;

    if !hid_write(h, report) {
        return ();
    }

    for i in 0..6 {
        let res = hid_read(h, 64, 500);
        let pct = parse_reply(res, event, tid);
        if type_of(pct) != "()" {
            return #{ level: pct };
        }
    }

    ()
}

fn parse_reply(report, event, tid) {
    if report.len() < 16 || report[0] != 0x02 {
        return ();
    }

    let plen = report[1];
    if plen < 13 || report.len() < 2 + plen {
        return ();
    }

    // payload 从 report[2] 起：p[0]=0x04 事件，p[4..5]=96 C3
    if report[2] != 0x04 || report[6] != 0x96 || report[7] != 0xC3 {
        return ();
    }
    // p[7]=event，p[8]=RET(0x10)
    if report[9] != event || report[10] != 0x10 {
        return ();
    }
    // p[9..10]=tid (LE)
    let rtid = report[11] + (report[12] << 8);
    if rtid != tid {
        return ();
    }

    // p[12]=percent，0xFF 表示该路不报告
    let pct = report[14];
    if pct == 0xFF || pct > 100 {
        return ();
    }
    pct
}

fn zeros(n) {
    let v = [];
    for i in 0..n {
        v.push(0);
    }
    v
}

/// sum(arr[from..to])
fn sum_range(arr, from, to) {
    let s = 0;
    for i in from..to {
        s += arr[i];
    }
    s
}
