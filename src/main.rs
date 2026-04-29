use std::error::Error;

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    const LOL_API_URL: &str = "https://127.0.0.1:2999/liveclientdata/allgamedata";

    let client = reqwest::Client::builder()
        .danger_accept_invalid_certs(true)
        .build()?;

    let response = client.get(LOL_API_URL).send().await?;

    println!("{:?}", response);

    Ok(())
}
