use std::error::Error as StdError;
use std::iter;
use std::time::Duration;

use reqwest::Client;
use reqwest::header::{CONTENT_TYPE, ETAG};
use rusty_s3::actions::{CompleteMultipartUploadResponse, CreateMultipartUpload};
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

    let mut action = bucket.create_multipart_upload(Some(&credentials), KEY);
    // See `CreateMultipartUpload`'s docs for where object headers belong,
    // and `S3Action::headers_mut`'s docs for which ones are signed.
    action.headers_mut().insert("content-type", "image/jpeg");
    let url = action.sign(ONE_HOUR);
    let resp = client
        .post(url)
        .header(CONTENT_TYPE, "image/jpeg")
        .send()
        .await?
        .error_for_status()?;
    let body = resp.text().await?;

    let multipart = CreateMultipartUpload::parse_response(&body)?;

    println!(
        "multipart upload created - upload id: {}",
        multipart.upload_id()
    );

    if let Err(err) = upload(&client, &bucket, &credentials, multipart.upload_id()).await {
        // the uploaded parts consume storage until the upload is completed or
        // aborted, and uploads can still be left behind, like when the
        // process crashes, so the bucket should also have a lifecycle rule
        // aborting incomplete uploads
        let action = bucket.abort_multipart_upload(Some(&credentials), KEY, multipart.upload_id());
        let url = action.sign(ONE_HOUR);
        client.delete(url).send().await?.error_for_status()?;

        println!("multipart upload aborted");
        return Err(err);
    }

    Ok(())
}

async fn upload(
    client: &Client,
    bucket: &Bucket,
    credentials: &Credentials,
    upload_id: &str,
) -> Result<(), Box<dyn StdError>> {
    let part_upload = bucket.upload_part(Some(credentials), KEY, 1, upload_id);
    let url = part_upload.sign(ONE_HOUR);

    let body = "123456789";
    let resp = client
        .put(url)
        .body(body)
        .send()
        .await?
        .error_for_status()?;
    let etag = resp
        .headers()
        .get(ETAG)
        .ok_or("UploadPart response is missing the ETag")?
        .to_str()?;

    println!("etag: {etag}");

    let action =
        bucket.complete_multipart_upload(Some(credentials), KEY, upload_id, iter::once(etag));
    let url = action.sign(ONE_HOUR);

    let resp = client
        .post(url)
        .body(action.body()?)
        .send()
        .await?
        .error_for_status()?;
    let body = resp.text().await?;
    // S3 can respond with `200 OK` and still fail, reporting the `Error` in the body
    let completed = CompleteMultipartUploadResponse::parse(&body)
        .map_err(|err| format!("CompleteMultipartUpload failed: {err}: {body}"))?;
    println!("it worked! etag: {}", completed.etag());

    Ok(())
}
