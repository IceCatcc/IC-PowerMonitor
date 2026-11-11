fn main() {
    for line in power_monitor_lib::providers::hid::debug_dump() {
        println!("{}", line);
    }
}
