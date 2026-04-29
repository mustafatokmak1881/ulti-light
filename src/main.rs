mod services;
use std::error::Error;

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    let result = services::lolapi::get_data().await;
    println!("{:?}", result);

    Ok(())
}



