use serialport::{SerialPortInfo, SerialPortType};

fn is_esp32c3supermini(p: &SerialPortInfo) -> bool {
    // Referans üzerinden eşleşme (pattern matching) yapıyoruz
    if let SerialPortType::UsbPort(info) = &p.port_type {
        // VID ve PID kontrolü
        return info.vid == 0x303a && info.pid == 0x1001;
    }
    false
}

fn main() {
    // Portları listele ve hatayı yönet
    let ports = match serialport::available_ports() {
        Ok(p) => p,
        Err(e) => {
            eprintln!("Portlar listelenemedi: {:?}", e);
            return; // Programı sonlandır
        }
    };

    // 'find' içindeki '|&p|' kullanımı && sorununu çözer
    let found_port = ports.iter().find(|&p| is_esp32c3supermini(p));

    match found_port {
        Some(port) => {
            println!("🚀 ESP32-C3 SuperMini bulundu!");
            println!("📍 Port Adı: {}", port.port_name);
            
            // USB detaylarını da yazdıralım (opsiyonel)
            if let SerialPortType::UsbPort(info) = &port.port_type {
                println!("🆔 Seri No: {:?}", info.serial_number.as_deref().unwrap_or("Yok"));
            }
        }
        None => {
            println!("⚠️ ESP32-C3 SuperMini bulunamadı. Bağlantıyı veya VID/PID değerlerini kontrol et.");
        }
    }
}