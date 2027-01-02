use std::time::Duration;

use rusty_s3::{Bucket, Credentials, S3Action as _, UrlStyle};

const ONE_HOUR: Duration = Duration::from_secs(3600);

fn main() {
    let endpoint = "http://localhost:9000".parse().unwrap();
    let key = "minioadmin";
    let secret = "minioadmin";
    let region = "minio";

    let bucket = Bucket::new(endpoint, UrlStyle::Path, "rusty-s3-example", region).unwrap();
    let credentials = Credentials::new(key, secret);

    let mut action = bucket.put_object(Some(&credentials), "duck.jpg");
    // See `S3Action::headers_mut` and `PutObject`'s docs: signed headers
    // must be sent with the exact same values, plus `Content-Length`.
    action
        .headers_mut()
        .insert("x-amz-storage-class", "STANDARD_IA");
    let signed_url = action.sign(ONE_HOUR);

    println!("url: {signed_url}");
}
