use std::iter;
use std::time::Duration;

use instant_xml::FromXml;
use jiff::Timestamp;
use url::Url;

use crate::actions::{Method, S3_XML_NS, S3Action};
use crate::signing::sign;
use crate::sorting_iter::SortingIterator;
use crate::{Bucket, Credentials, Map};

/// Create a multipart upload.
///
/// A few advantages of multipart uploads are:
///
/// * being able to resume without having to start over from the beginning
/// * parallelizing the uploads across multiple threads
///
/// Headers which describe or configure the object, like `content-type`,
/// `cache-control`, `content-disposition`, `x-amz-meta-*` or
/// `x-amz-storage-class`, must be sent with this request (see
/// [`headers_mut`][S3Action::headers_mut] for which ones must also be signed):
/// setting them on [`UploadPart`][crate::actions::UploadPart] or
/// [`CompleteMultipartUpload`][crate::actions::CompleteMultipartUpload] has no
/// effect or is rejected.
///
/// Find out more about `CreateMultipartUpload` from the [AWS API Reference][api]
///
/// [api]: https://docs.aws.amazon.com/AmazonS3/latest/API/API_CreateMultipartUpload.html
#[allow(clippy::module_name_repetitions)]
#[derive(Debug, Clone)]
pub struct CreateMultipartUpload<'a> {
    bucket: &'a Bucket,
    credentials: Option<&'a Credentials>,
    object: &'a str,

    query: Map<'a>,
    headers: Map<'a>,
}

/// The response of a [`CreateMultipartUpload`] request
#[allow(clippy::module_name_repetitions)]
#[derive(Debug, Clone)]
pub struct CreateMultipartUploadResponse(InnerCreateMultipartUploadResponse);

#[derive(Debug, Clone, FromXml)]
#[xml(rename = "InitiateMultipartUploadResult", ns(S3_XML_NS))]
struct InnerCreateMultipartUploadResponse {
    #[xml(rename = "UploadId")]
    upload_id: String,
}

impl<'a> CreateMultipartUpload<'a> {
    /// Construct a new `CreateMultipartUpload` action
    ///
    /// Without `credentials` the request isn't signed.
    #[inline]
    #[must_use]
    pub const fn new(
        bucket: &'a Bucket,
        credentials: Option<&'a Credentials>,
        object: &'a str,
    ) -> Self {
        Self {
            bucket,
            credentials,
            object,

            query: Map::new(),
            headers: Map::new(),
        }
    }

    /// Parse the XML response from S3
    ///
    /// # Errors
    ///
    /// Will return an error if the body is not valid XML
    pub fn parse_response(s: &str) -> Result<CreateMultipartUploadResponse, instant_xml::Error> {
        let parsed = instant_xml::from_str(s)?;
        Ok(CreateMultipartUploadResponse(parsed))
    }
}

impl CreateMultipartUploadResponse {
    /// The ID of the multipart upload, which the other multipart upload
    /// actions need
    #[must_use]
    pub fn upload_id(&self) -> &str {
        &self.0.upload_id
    }
}

impl<'a> S3Action<'a> for CreateMultipartUpload<'a> {
    const METHOD: Method = Method::Post;

    fn query_mut(&mut self) -> &mut Map<'a> {
        &mut self.query
    }

    fn headers_mut(&mut self) -> &mut Map<'a> {
        &mut self.headers
    }

    fn sign_with_time(&self, expires_in: Duration, time: &Timestamp) -> Url {
        let url = self.bucket.object_url(self.object);
        let query = SortingIterator::new(iter::once(("uploads", "1")), self.query.iter());

        match self.credentials {
            Some(credentials) => sign(
                time,
                Self::METHOD,
                url,
                credentials.key(),
                credentials.secret(),
                credentials.token(),
                self.bucket.region(),
                expires_in.as_secs(),
                query,
                self.headers.iter(),
            ),
            None => crate::signing::util::add_query_params(url, query),
        }
    }
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;
    use crate::{Bucket, Credentials, UrlStyle};

    #[test]
    fn aws_example() {
        // Fri, 24 May 2013 00:00:00 GMT
        let date = Timestamp::from_second(1_369_353_600).unwrap();
        let expires_in = Duration::from_secs(86400);

        let endpoint = "https://s3.amazonaws.com".parse().unwrap();
        let bucket = Bucket::new(
            endpoint,
            UrlStyle::VirtualHost,
            "examplebucket",
            "us-east-1",
        )
        .unwrap();
        let credentials = Credentials::new(
            "AKIAIOSFODNN7EXAMPLE",
            "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY",
        );

        let action = CreateMultipartUpload::new(&bucket, Some(&credentials), "test.txt");

        let url = action.sign_with_time(expires_in, &date);
        let expected = "https://examplebucket.s3.amazonaws.com/test.txt?X-Amz-Algorithm=AWS4-HMAC-SHA256&X-Amz-Credential=AKIAIOSFODNN7EXAMPLE%2F20130524%2Fus-east-1%2Fs3%2Faws4_request&X-Amz-Date=20130524T000000Z&X-Amz-Expires=86400&X-Amz-SignedHeaders=host&uploads=1&X-Amz-Signature=a6289f9e5ff2a914c6e324403bcd00b1d258c568487faa50d317ef0910c25c0a";

        assert_eq!(expected, url.as_str());
    }

    #[test]
    fn anonymous_custom_query() {
        let expires_in = Duration::from_secs(86400);

        let endpoint = "https://s3.amazonaws.com".parse().unwrap();
        let bucket = Bucket::new(
            endpoint,
            UrlStyle::VirtualHost,
            "examplebucket",
            "us-east-1",
        )
        .unwrap();

        let mut action = CreateMultipartUpload::new(&bucket, None, "test.txt");
        action.query_mut().insert("x-id", "CreateMultipartUpload");

        let url = action.sign(expires_in);
        let expected =
            "https://examplebucket.s3.amazonaws.com/test.txt?uploads=1&x-id=CreateMultipartUpload";

        assert_eq!(expected, url.as_str());
    }
}
