use std::error::Error as StdError;
use std::time::Duration;

use reqwest::Client;
use rusty_s3::actions::ListObjectsV2;
use rusty_s3::{Bucket, Credentials, S3Action as _, UrlStyle};

const ONE_HOUR: Duration = Duration::from_secs(3600);

#[tokio::main]
async fn main() -> Result<(), Box<dyn StdError>> {
    let client = Client::new();

    let endpoint = "http://localhost:9000".parse().unwrap();
    let key = "minioadmin";
    let secret = "minioadmin";
    let region = "minio";

    let bucket = Bucket::new(endpoint, UrlStyle::Path, "rusty-s3-example", region).unwrap();
    let credentials = Credentials::new(key, secret);

    let mut continuation_token: Option<String> = None;
    loop {
        let mut action = bucket.list_objects_v2(Some(&credentials));
        if let Some(token) = &continuation_token {
            action.with_continuation_token(token);
        }
        let signed_url = action.sign(ONE_HOUR);

        let resp = client.get(signed_url).send().await?.error_for_status()?;
        let text = resp.text().await?;

        let parsed = ListObjectsV2::parse_response(&text)?;

        for content in &parsed.contents {
            println!(
                "key: {} size: {:?} last_modified: {:?} etag: {:?}",
                content.key, content.size, content.last_modified, content.etag
            );
        }

        match parsed.next_continuation_token {
            Some(token) => continuation_token = Some(token),
            None => break,
        }
    }

    Ok(())
}
