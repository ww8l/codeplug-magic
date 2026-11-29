//! USB serial ports that are never a programming port.
//!
//! Yaesu's radios with a built-in Silicon Labs CP2105 (the FT-891, and the same
//! bridge in its siblings) show up as TWO COM ports: the "Enhanced" one carries
//! CAT, the "Standard" one carries the PTT/keying lines (measured on an FT-891,
//! #53: COM4 = Enhanced = USB interface MI_00, COM3 = Standard = MI_01). Windows
//! lists the Standard one first, so every port picker here — which takes the
//! first USB port — defaulted to the PTT line, and a program run failed with
//! "did not answer". Worse, on a radio whose DATA/SSB PTT SELECT is RTS or DTR,
//! opening that port can key the transmitter.

use serialport::{SerialPortInfo, SerialPortType, UsbPortInfo};

const SILABS: u16 = 0x10C4;
const CP2105: u16 = 0xEA70;

/// Whether `info` is a CP2105's Standard (PTT/keying) port.
///
/// Interface 1 on Windows and Linux; the product string says "Standard COM
/// Port" on Windows too, and either is enough. ⚠ The interface rule is the
/// crate's account on macOS (it reports the data interface there, which on a
/// CP2105 is the same single interface per port) — unmeasured on a Mac.
pub(crate) fn is_cp2105_ptt_port(info: &UsbPortInfo) -> bool {
    if info.vid != SILABS || info.pid != CP2105 {
        return false;
    }
    info.interface == Some(1)
        || info.product.as_deref().is_some_and(|p| p.contains("Standard COM Port"))
}

fn usb(p: &SerialPortInfo) -> Option<&UsbPortInfo> {
    match &p.port_type {
        SerialPortType::UsbPort(i) => Some(i),
        _ => None,
    }
}

/// If `port` is a CP2105's PTT/keying port, the message to refuse it with —
/// naming the CAT port beside it when the OS lists one. Checked BEFORE the
/// port is opened, since opening is what can key the radio.
pub(crate) fn refuse_ptt_port(port: &str) -> Option<String> {
    let ports = serialport::available_ports().ok()?;
    let me = ports.iter().find(|p| p.port_name == port)?;
    let info = usb(me)?;
    if !is_cp2105_ptt_port(info) {
        return None;
    }
    let cat = ports
        .iter()
        .filter(|p| p.port_name != port)
        .filter_map(|p| usb(p).map(|i| (p, i)))
        .find(|(_, i)| {
            i.vid == info.vid
                && i.pid == info.pid
                && i.serial_number == info.serial_number
                && !is_cp2105_ptt_port(i)
        })
        .map(|(p, _)| p.port_name.clone());
    Some(format!(
        "{port} is the radio's Standard COM port — its PTT/keying line, not CAT. Pick the \
         Enhanced COM port{} instead. (It was not opened.)",
        cat.map(|c| format!(" ({c})")).unwrap_or_default()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(vid: u16, pid: u16, interface: Option<u8>, product: &str) -> UsbPortInfo {
        UsbPortInfo {
            vid,
            pid,
            serial_number: Some("0123".into()),
            manufacturer: Some("Silicon Labs".into()),
            product: Some(product.into()),
            interface,
        }
    }

    #[test]
    fn the_cp2105_standard_port_is_the_ptt_line_and_the_enhanced_one_is_not() {
        // As Windows reported Tim's FT-891 (#53).
        let std = "Silicon Labs Dual CP2105 USB to UART Bridge: Standard COM Port (COM3)";
        let enh = "Silicon Labs Dual CP2105 USB to UART Bridge: Enhanced COM Port (COM4)";
        assert!(is_cp2105_ptt_port(&info(0x10C4, 0xEA70, Some(1), std)));
        assert!(!is_cp2105_ptt_port(&info(0x10C4, 0xEA70, Some(0), enh)));
        // Either signal alone is enough.
        assert!(is_cp2105_ptt_port(&info(0x10C4, 0xEA70, None, std)));
        let generic = "CP2105 Dual USB to UART Bridge Controller";
        assert!(is_cp2105_ptt_port(&info(0x10C4, 0xEA70, Some(1), generic)));
        // A single CP2102 cable (every other radio's) is never refused.
        assert!(!is_cp2105_ptt_port(&info(0x10C4, 0xEA60, Some(1), "CP2102 USB to UART Bridge Controller")));
    }
}
