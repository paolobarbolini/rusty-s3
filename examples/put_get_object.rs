use std::error::Error as StdError;
use std::time::Duration;

use reqwest::Client;
use reqwest::header::CONTENT_LENGTH;
use rusty_s3::{Bucket, Credentials, S3Action as _, UrlStyle};

const ONE_HOUR: Duration = Duration::from_secs(3600);
const KEY: &str = "duck.jpg";

#[tokio::main]
async fn main() -> Result<(), Box<dyn StdError>> {
    let client = Client::new();

    let endpoint = "http://localhost:9000".parse().unwrap();
    let key = "minioadmin";
    let secret = "minioadmin";
    let region = "minio";

    let bucket = Bucket::new(endpoint, UrlStyle::Path, "rusty-s3-example", region).unwrap();
    let credentials = Credentials::new(key, secret);

    let body = vec![b'd'; 1024];

    let action = bucket.put_object(Some(&credentials), KEY);
    let url = action.sign(ONE_HOUR);
    client
        .put(url)
        .body(body.clone())
        .send()
        .await?
        .error_for_status()?;
    println!("uploaded {KEY} ({} bytes)", body.len());

    let action = bucket.head_object(Some(&credentials), KEY);
    let url = action.sign(ONE_HOUR);
    let resp = client.head(url).send().await?.error_for_status()?;
    let content_length = resp
        .headers()
        .get(CONTENT_LENGTH)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("unknown");
    println!("{KEY} content-length: {content_length}");

    let action = bucket.get_object(Some(&credentials), KEY);
    let url = action.sign(ONE_HOUR);
    let downloaded = client
        .get(url)
        .send()
        .await?
        .error_for_status()?
        .bytes()
        .await?;
    println!("downloaded {KEY} ({} bytes)", downloaded.len());

    if body.as_slice() != &downloaded[..] {
        return Err("downloaded object does not match the uploaded body".into());
    }

    Ok(())
}
