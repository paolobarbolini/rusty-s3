use std::error::Error as StdError;
use std::time::Duration;

use reqwest::Client;
use rusty_s3::actions::{DeleteObjectsResponse, ObjectIdentifier};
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

    let objects = [
        ObjectIdentifier::new(KEY.to_owned()),
        ObjectIdentifier::new("tamo.jpg".to_owned()),
    ];

    let action = bucket.delete_objects(Some(&credentials), objects.iter());
    // `body_with_md5` consumes the action, so sign the request first.
    let url = action.sign(ONE_HOUR);
    let (body, content_md5) = action.body_with_md5()?;

    let text = client
        .post(url)
        .header("Content-MD5", content_md5)
        .body(body)
        .send()
        .await?
        .error_for_status()?
        .text()
        .await?;

    let parsed = DeleteObjectsResponse::parse(&text)?;

    for deleted in &parsed.deleted {
        println!("deleted: {}", deleted.key);
    }
    for error in &parsed.errors {
        eprintln!(
            "failed to delete {}: {}: {}",
            error.key, error.code, error.message
        );
    }

    // See `DeleteObjectsResponse`'s docs: check `errors` even on `200 OK`.
    if !parsed.errors.is_empty() {
        return Err(format!("{} object(s) could not be deleted", parsed.errors.len()).into());
    }

    Ok(())
}
