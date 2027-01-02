use std::error::Error as StdError;
use std::time::Duration;

use reqwest::Client;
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

    let action = bucket.create_bucket(&credentials);
    let signed_url = action.sign(ONE_HOUR);

    // See `CreateBucket::body`'s docs for when this body is required.
    client
        .put(signed_url)
        .body(action.body()?)
        .send()
        .await?
        .error_for_status()?;

    println!("bucket `{}` created", bucket.name());

    Ok(())
}
