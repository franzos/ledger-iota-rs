/// Diagnostic tool — probes the Ledger at each layer and prints what comes back.
///
/// Run with the device in different states (IOTA app open, locked, dashboard,
/// wrong app, unplugged) and compare the output.
use ledger_iota::LedgerError;

fn main() {
    #[cfg(feature = "hid")]
    {
        use ledger_iota::transport::hid::HidTransport;

        // 1. USB presence (no device open)
        let present = HidTransport::is_device_present();
        println!("usb present: {present}");

        if !present {
            println!("-> no Ledger found on USB, nothing else to try");
            return;
        }

        // 2. Open HID handle
        let transport = match HidTransport::new() {
            Ok(t) => {
                println!("hid open:    ok ({})", t.device_type());
                t
            }
            Err(e) => {
                println!("hid open:    FAILED — {e}");
                return;
            }
        };

        // 3. Send GET_VERSION via LedgerIota (wraps the transport)
        let ledger = ledger_iota::LedgerIota::with_transport(Box::new(transport));
        match ledger.get_version() {
            Ok(v) => println!("get_version: {v} (app name: {:?})", v.name),
            Err(LedgerError::DeviceLocked) => println!("get_version: DEVICE LOCKED (0x5515)"),
            Err(LedgerError::AppNotOpen) => println!("get_version: APP NOT OPEN (0x6E01)"),
            Err(LedgerError::WrongApp(name)) => {
                println!("get_version: WRONG APP (0x6E00, {name:?})")
            }
            Err(e) => println!("get_version: ERROR — {e}"),
        }

        // 4. check_status() summary
        println!("status:      {:?}", ledger.check_status());

        // 5. reconnect test (pass --reconnect to enable)
        if std::env::args().any(|a| a == "--reconnect") {
            println!("\n--- reconnect test ---");
            let secs: u64 = std::env::args()
                .skip_while(|a| a != "--wait")
                .nth(1)
                .and_then(|s| s.parse().ok())
                .unwrap_or(90);
            println!(
                "waiting {secs}s — lock/unplug/swap app, then restore before time runs out..."
            );
            std::thread::sleep(std::time::Duration::from_secs(secs));

            print!("reconnect:   ");
            match ledger.reconnect() {
                Ok(()) => println!("ok"),
                Err(e) => println!("FAILED — {e}"),
            }
            println!("status:      {:?}", ledger.check_status());
        }
    }
    #[cfg(not(feature = "hid"))]
    {
        eprintln!("enable the 'hid' feature to use USB transport");
    }
}
