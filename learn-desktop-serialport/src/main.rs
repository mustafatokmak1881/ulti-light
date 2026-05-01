use serialport;

fn main() {
    match serialport::available_ports() {
        Ok(ports) => {
            if ports.is_empty() {
                println!("Serialport has not been in device");
            } else {
                for p in ports {
                    println!("{}", &p.port_name);
                    println!("{:?}", &p.port_type);
                }
            }
        }
        Err(e) => {
            eprintln!("Ports cannot list: {:?}", e);
        }
    }
}
