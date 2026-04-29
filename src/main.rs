use std::error::Error;

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    let LOL_API_URL = "https://127.0.0.1:2999/liveclientdata/allgamedata";

    let client = reqwest::Client::new();
    let data = client.get(LOL_API_URL).send().await;

    println!("{:?}", data);

    Ok(())
}
