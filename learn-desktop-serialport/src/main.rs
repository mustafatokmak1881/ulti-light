use serialport::{self, SerialPortInfo};

fn is_esp32c3supermini(p: &SerialPortInfo) -> bool {
    if let serialport::SerialPortType::UsbPort(info) = &p.port_type {
        return info.vid == 0x303a && info.pid == 0x1001;
    } else {
        false
    }
}

fn main() {
    match serialport::available_ports() {
        Ok(ports) => {
            if ports.is_empty() {
                println!("Serialport has not been in device");
            } else {
                let founded_port = ports
                    .iter()
                    .find(|p: && SerialPortInfo| is_esp32c3supermini(p));
                println!("{:?}", founded_port);
            }
        }
        Err(e) => {
            eprintln!("Ports cannot list: {:?}", e);
        }
    }
}
