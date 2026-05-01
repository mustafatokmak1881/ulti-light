use serialport;

fn main() {
    match serialport::available_ports() {
        Ok(ports) => {
            if ports.len() > 0 {
                for port in ports {
                    println!("Port: {}", port.port_name);
                }
            }
        }
        Err(e) => {
            eprintln!("Ports cannot list: {:?}", e);
        }
    }
}
