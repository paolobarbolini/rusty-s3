use std::error::Error as StdError;
use std::time::Duration;

use reqwest::Client;
use reqwest::header::{CONTENT_TYPE, ETAG};
use rusty_s3::actions::{CompleteMultipartUploadResponse, CreateMultipartUpload};
use rusty_s3::{Bucket, Credentials, S3Action as _, UrlStyle};

const ONE_HOUR: Duration = Duration::from_secs(3600);
const KEY: &str = "duck.jpg";
const PART_COUNT: u16 = 2;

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
        // Parts use storage until completed or aborted; see `AbortMultipartUpload`'s docs.
        let action = bucket.abort_multipart_upload(Some(&credentials), KEY, multipart.upload_id());
        let url = action.sign(ONE_HOUR);
        match client
            .delete(url)
            .send()
            .await
            .and_then(reqwest::Response::error_for_status)
        {
            Ok(_) => println!("multipart upload aborted"),
            Err(abort_err) => {
                // Don't mask the original upload error with an abort failure.
                eprintln!("failed to abort multipart upload: {abort_err}");
            }
        }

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
    let mut etags = Vec::new();

    // Non-final parts must be at least 5 MiB; see `UploadPart`'s docs.
    for part_number in 1..=PART_COUNT {
        let body = if part_number < PART_COUNT {
            vec![b' '; 5 * 1024 * 1024]
        } else {
            b"a smaller final part".to_vec()
        };

        let action = bucket.upload_part(Some(credentials), KEY, part_number, upload_id);
        let url = action.sign(ONE_HOUR);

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
            .to_str()?
            .to_owned();

        println!("part {part_number} etag: {etag}");
        etags.push(etag);
    }

    let action = bucket.complete_multipart_upload(
        Some(credentials),
        KEY,
        upload_id,
        etags.iter().map(String::as_str),
    );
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
