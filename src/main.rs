use std::error::Error;
use serde_json::Value;

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    let result = get_data().await;
    println!("{:?}", result);

    Ok(())
}

async fn get_data() -> Result<Value, Box<dyn Error>> {
    const LOL_API_URL: &str = "https://127.0.0.1:2999/liveclientdata/allgamedata";

    let client = reqwest::Client::builder()
        .danger_accept_invalid_certs(true)
        .build()?;

    let response = client.get(LOL_API_URL).send().await?;
    let response_json: Value = response.json().await?;

    Ok(response_json)
}
