//! Listing the objects of a bucket, with `ListObjectsV2`

use std::borrow::Cow;
use std::time::Duration;

use instant_xml::FromXml;
use jiff::Timestamp;
use percent_encoding::percent_decode_str;
use url::Url;

use crate::actions::{Method, S3_XML_NS, S3Action};
use crate::signing::sign;
use crate::{Bucket, Credentials, Map};

/// List all objects in the bucket.
///
/// Keys are listed in UTF-8 binary order. Setting both
/// [`with_prefix`][Self::with_prefix] (like `"dir/"`) and
/// [`with_delimiter`][Self::with_delimiter] (like `"/"`) lists only the keys
/// directly under that prefix in [`ListObjectsV2Response::contents`], while
/// grouping keys with another delimiter after the prefix into
/// [`ListObjectsV2Response::common_prefixes`] (like `"dir/subdir/"`).
///
/// If `next_continuation_token` is `Some` the response is truncated, and the
/// rest of the list can be retrieved by reusing the `ListObjectsV2` action
/// but with [`with_continuation_token`][Self::with_continuation_token] set to
/// the value of `next_continuation_token` received in the previous response.
///
/// Find out more about `ListObjectsV2` from the [AWS API Reference][api]
///
/// [api]: https://docs.aws.amazon.com/AmazonS3/latest/API/API_ListObjectsV2.html
#[allow(clippy::module_name_repetitions)]
#[derive(Debug, Clone)]
pub struct ListObjectsV2<'a> {
    bucket: &'a Bucket,
    credentials: Option<&'a Credentials>,

    query: Map<'a>,
    headers: Map<'a>,
}

#[allow(clippy::module_name_repetitions)]
/// The response of a [`ListObjectsV2`] request
#[derive(Debug, Clone, FromXml)]
#[xml(rename = "ListBucketResult", ns(S3_XML_NS))]
pub struct ListObjectsV2Response {
    /// The listed objects
    pub contents: Vec<ListObjectsContent>,

    /// The maximum number of keys the response could contain
    #[xml(rename = "MaxKeys")]
    pub max_keys: Option<u16>,
    /// The keys grouped by their common prefix, when there's a delimiter
    pub common_prefixes: Vec<CommonPrefixes>,
    /// The token to continue listing from, if the list is truncated
    #[xml(rename = "NextContinuationToken")]
    pub next_continuation_token: Option<String>,
    /// The key after which the list starts, if the request had one
    #[xml(rename = "StartAfter")]
    pub start_after: Option<String>,
    /// How the keys are encoded in the response, if they are
    #[xml(rename = "EncodingType")]
    pub encoding_type: Option<String>,
}

#[derive(FromXml)]
#[xml(rename = "ListBucketResult", ns(S3_XML_NS))]
struct InnerListObjectsV2Response {
    contents: Vec<ListObjectsContent>,
    #[xml(rename = "MaxKeys")]
    max_keys: Option<u16>,
    common_prefixes: Vec<CommonPrefixes>,
    #[xml(rename = "IsTruncated")]
    is_truncated: Option<bool>,
    #[xml(rename = "NextContinuationToken")]
    next_continuation_token: Option<String>,
    #[xml(rename = "StartAfter")]
    start_after: Option<String>,
    #[xml(rename = "EncodingType")]
    encoding_type: Option<String>,
}

/// An object listed by [`ListObjectsV2`]
#[derive(Debug, Clone, FromXml)]
#[xml(rename = "Contents", ns(S3_XML_NS))]
pub struct ListObjectsContent {
    /// The entity tag of the object
    ///
    /// Includes the surrounding quotes, like
    /// `"\"bfd537a51d15208163231b0711e0b1f3\""`.
    #[xml(rename = "ETag")]
    pub etag: Option<String>,
    /// The key of the object
    #[xml(rename = "Key")]
    pub key: String,
    /// When the object was last modified
    #[xml(rename = "LastModified")]
    pub last_modified: Option<Timestamp>,
    /// The owner of the object, which S3 only returns if asked to
    pub owner: Option<ListObjectsOwner>,
    /// The size of the object, in bytes
    #[xml(rename = "Size")]
    pub size: Option<u64>,
    /// The storage class of the object
    #[xml(rename = "StorageClass")]
    pub storage_class: Option<String>,
}

/// The owner of an object listed by [`ListObjectsV2`]
#[derive(Debug, Clone, FromXml)]
#[xml(rename = "Owner", ns(S3_XML_NS))]
pub struct ListObjectsOwner {
    /// The ID of the owner
    #[xml(rename = "ID")]
    pub id: String,
    /// The display name of the owner
    #[xml(rename = "DisplayName")]
    pub display_name: Option<String>,
}

/// Keys grouped by [`ListObjectsV2`] because they have a common prefix
#[derive(Debug, Clone, FromXml)]
#[xml(rename = "CommonPrefixes", ns(S3_XML_NS))]
pub struct CommonPrefixes {
    /// The common prefix of the keys, up to the first delimiter after the
    /// prefix of the request
    #[xml(rename = "Prefix")]
    pub prefix: String,
}

impl<'a> ListObjectsV2<'a> {
    /// Construct a new `ListObjectsV2` action
    ///
    /// Without `credentials` the request isn't signed.
    #[must_use]
    pub fn new(bucket: &'a Bucket, credentials: Option<&'a Credentials>) -> Self {
        let mut query = Map::new();
        query.insert("list-type", "2");
        query.insert("encoding-type", "url");

        Self {
            bucket,
            credentials,

            query,
            headers: Map::new(),
        }
    }

    /// Limits the response to keys that begin with the specified prefix.
    ///
    /// See <https://docs.aws.amazon.com/AmazonS3/latest/API/API_ListObjectsV2.html#API_ListObjectsV2_RequestSyntax> for more information.
    ///
    /// # Example
    ///
    /// ```
    /// # let bucket = rusty_s3::Bucket::new("https://s3.dualstack.eu-west-1.amazonaws.com".parse().unwrap(), rusty_s3::UrlStyle::VirtualHost, "rusty-s3", "eu-west-1").unwrap();
    /// let mut list = bucket.list_objects_v2(None);
    /// list.with_prefix("dir/");
    /// ```
    pub fn with_prefix(&mut self, prefix: impl Into<Cow<'a, str>>) {
        self.query_mut().insert("prefix", prefix);
    }

    /// Group keys by `delimiter`.
    ///
    /// Keys which contain `delimiter` after the prefix (if any) are grouped
    /// into [`ListObjectsV2Response::common_prefixes`], up to and including
    /// the first `delimiter`, instead of being listed in
    /// [`ListObjectsV2Response::contents`].
    ///
    /// See <https://docs.aws.amazon.com/AmazonS3/latest/API/API_ListObjectsV2.html#API_ListObjectsV2_RequestSyntax> for more information.
    ///
    /// # Example
    ///
    /// ```
    /// # let bucket = rusty_s3::Bucket::new("https://s3.dualstack.eu-west-1.amazonaws.com".parse().unwrap(), rusty_s3::UrlStyle::VirtualHost, "rusty-s3", "eu-west-1").unwrap();
    /// let mut list = bucket.list_objects_v2(None);
    /// list.with_delimiter("/");
    /// ```
    pub fn with_delimiter(&mut self, delimiter: impl Into<Cow<'a, str>>) {
        self.query_mut().insert("delimiter", delimiter);
    }

    /// Only list keys that come after `start_after` in UTF-8 binary order.
    ///
    /// `start_after` doesn't need to be the key of an existing object.
    ///
    /// See <https://docs.aws.amazon.com/AmazonS3/latest/API/API_ListObjectsV2.html#API_ListObjectsV2_RequestSyntax> for more information.
    ///
    /// # Example
    ///
    /// ```
    /// # let bucket = rusty_s3::Bucket::new("https://s3.dualstack.eu-west-1.amazonaws.com".parse().unwrap(), rusty_s3::UrlStyle::VirtualHost, "rusty-s3", "eu-west-1").unwrap();
    /// let mut list = bucket.list_objects_v2(None);
    /// list.with_start_after("dir/file.txt");
    /// ```
    pub fn with_start_after(&mut self, start_after: impl Into<Cow<'a, str>>) {
        self.query_mut().insert("start-after", start_after);
    }

    /// Continue a truncated listing from `continuation_token`.
    ///
    /// Pass the
    /// [`next_continuation_token`][ListObjectsV2Response::next_continuation_token]
    /// of the previous response.
    ///
    /// See <https://docs.aws.amazon.com/AmazonS3/latest/API/API_ListObjectsV2.html#API_ListObjectsV2_RequestSyntax> for more information.
    ///
    /// # Example
    ///
    /// ```
    /// # let bucket = rusty_s3::Bucket::new("https://s3.dualstack.eu-west-1.amazonaws.com".parse().unwrap(), rusty_s3::UrlStyle::VirtualHost, "rusty-s3", "eu-west-1").unwrap();
    /// let mut list = bucket.list_objects_v2(None);
    /// list.with_continuation_token("1ueGcxLPRx1Tr/XYExHnhbYLgveDs2J/wm36Hy4vbOwM=");
    /// ```
    pub fn with_continuation_token(&mut self, continuation_token: impl Into<Cow<'a, str>>) {
        self.query_mut()
            .insert("continuation-token", continuation_token);
    }

    /// Sets the maximum number of keys returned in the response.
    ///
    /// By default, the action returns up to 1,000 key names.
    /// The response might contain fewer keys but will never contain more.
    ///
    /// Values above [`u16::MAX`] are clamped to it, so that the `MaxKeys`
    /// value which some S3-compatible servers echo back always fits in
    /// [`ListObjectsV2Response::max_keys`]. Amazon S3 never returns more than
    /// 1,000 keys per request anyway.
    ///
    /// See <https://docs.aws.amazon.com/AmazonS3/latest/API/API_ListObjectsV2.html#API_ListObjectsV2_RequestSyntax> for more information.
    ///
    /// # Example
    ///
    /// ```
    /// # let bucket = rusty_s3::Bucket::new("https://s3.dualstack.eu-west-1.amazonaws.com".parse().unwrap(), rusty_s3::UrlStyle::VirtualHost, "rusty-s3", "eu-west-1").unwrap();
    /// let mut list = bucket.list_objects_v2(None);
    /// list.with_max_keys(100);
    /// ```
    pub fn with_max_keys(&mut self, max_keys: usize) {
        let max_keys = u16::try_from(max_keys).unwrap_or(u16::MAX);
        self.query_mut().insert("max-keys", max_keys.to_string());
    }

    /// Parse the XML response from S3 into a struct.
    ///
    /// Since `ListObjectsV2` asks for the keys to be URL-encoded in the response,
    /// so that any key can be represented in XML, the keys, the common prefixes
    /// and `start_after` are URL-decoded.
    ///
    /// The continuation token is only kept if the response is truncated.
    ///
    /// # Errors
    ///
    /// Returns an error if the XML response could not be parsed, or if it's
    /// truncated without a continuation token to continue listing from.
    pub fn parse_response(s: &str) -> Result<ListObjectsV2Response, instant_xml::Error> {
        let InnerListObjectsV2Response {
            contents,
            max_keys,
            common_prefixes,
            is_truncated,
            next_continuation_token,
            start_after,
            encoding_type,
        } = instant_xml::from_str(s)?;

        // Without a token a truncated listing would silently end early, while
        // following a token given with a complete one would restart it, or
        // fail if the token is empty
        let next_continuation_token = match (is_truncated, next_continuation_token) {
            (Some(false), _) => None,
            (_, Some(token)) if !token.is_empty() => Some(token),
            (Some(true), _) => {
                return Err(instant_xml::Error::MissingValue(
                    "ListObjectsV2Response::next_continuation_token",
                ));
            }
            (None, _) => None,
        };

        let mut parsed = ListObjectsV2Response {
            contents,
            max_keys,
            common_prefixes,
            next_continuation_token,
            start_after,
            encoding_type,
        };

        // When `encoding-type=url` is requested (which `new` always does), S3
        // URL-encodes the key-related fields in the response. AWS S3 and MinIO
        // encode them like HTML forms do (a space becomes `+` and a literal `+`
        // becomes `%2B`), while other implementations (e.g. DigitalOcean Spaces)
        // percent-encode everything, so the values must be decoded to recover
        // the real keys.
        let url_encoded = parsed.encoding_type.as_deref() == Some("url");

        // S3 returns an Owner with an empty DisplayName and ID when fetch-owner is disabled
        for content in &mut parsed.contents {
            if let Some(owner) = &content.owner
                && owner.id.is_empty()
                && owner.display_name.as_deref().is_none_or(str::is_empty)
            {
                content.owner = None;
            }

            if url_encoded {
                url_decode_in_place(&mut content.key);
            }
        }

        if url_encoded {
            for prefix in &mut parsed.common_prefixes {
                url_decode_in_place(&mut prefix.prefix);
            }
            if let Some(start_after) = &mut parsed.start_after {
                url_decode_in_place(start_after);
            }
        }

        Ok(parsed)
    }
}

/// URL-decode `value` in place, decoding `+` as a space like
/// `application/x-www-form-urlencoded` does, leaving it untouched if it
/// does not decode to valid UTF-8.
fn url_decode_in_place(value: &mut String) {
    let plus_decoded = value.replace('+', " ");
    if let Ok(decoded) = percent_decode_str(&plus_decoded).decode_utf8() {
        *value = decoded.into_owned();
    }
}

impl<'a> S3Action<'a> for ListObjectsV2<'a> {
    const METHOD: Method = Method::Get;

    fn query_mut(&mut self) -> &mut Map<'a> {
        &mut self.query
    }

    fn headers_mut(&mut self) -> &mut Map<'a> {
        &mut self.headers
    }

    fn sign_with_time(&self, expires_in: Duration, time: &Timestamp) -> Url {
        let url = self.bucket.base_url().clone();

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
                self.query.iter(),
                self.headers.iter(),
            ),
            None => crate::signing::util::add_query_params(url, self.query.iter()),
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

        let action = ListObjectsV2::new(&bucket, Some(&credentials));

        let url = action.sign_with_time(expires_in, &date);
        let expected = "https://examplebucket.s3.amazonaws.com/?X-Amz-Algorithm=AWS4-HMAC-SHA256&X-Amz-Credential=AKIAIOSFODNN7EXAMPLE%2F20130524%2Fus-east-1%2Fs3%2Faws4_request&X-Amz-Date=20130524T000000Z&X-Amz-Expires=86400&X-Amz-SignedHeaders=host&encoding-type=url&list-type=2&X-Amz-Signature=58e7f65928710f045f6a7e1f7a32b3426b4895900fad799db66faa3ff8b18bd5";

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

        let mut action = ListObjectsV2::new(&bucket, None);
        action.query_mut().insert("continuation-token", "duck");

        let url = action.sign(expires_in);
        let expected = "https://examplebucket.s3.amazonaws.com/?continuation-token=duck&encoding-type=url&list-type=2";

        assert_eq!(expected, url.as_str());
    }

    #[test]
    fn anonymous_builders() {
        let expires_in = Duration::from_secs(86400);

        let endpoint = "https://s3.amazonaws.com".parse().unwrap();
        let bucket = Bucket::new(
            endpoint,
            UrlStyle::VirtualHost,
            "examplebucket",
            "us-east-1",
        )
        .unwrap();

        let mut action = ListObjectsV2::new(&bucket, None);
        action.with_prefix("tamo/");
        action.with_delimiter("/");
        action.with_start_after("tamo/duck.jpg");
        action.with_continuation_token("1ueGcxLPRx1Tr/XYExHnhbYLgveDs2J/wm36Hy4vbOwM=");
        action.with_max_keys(5);

        let url = action.sign(expires_in);
        let expected = "https://examplebucket.s3.amazonaws.com/?continuation-token=1ueGcxLPRx1Tr%2FXYExHnhbYLgveDs2J%2Fwm36Hy4vbOwM%3D&delimiter=%2F&encoding-type=url&list-type=2&max-keys=5&prefix=tamo%2F&start-after=tamo%2Fduck.jpg";

        assert_eq!(expected, url.as_str());
    }

    #[test]
    fn anonymous_prefix_with_space() {
        let expires_in = Duration::from_secs(86400);

        let endpoint = "https://s3.amazonaws.com".parse().unwrap();
        let bucket = Bucket::new(
            endpoint,
            UrlStyle::VirtualHost,
            "examplebucket",
            "us-east-1",
        )
        .unwrap();

        let mut action = ListObjectsV2::new(&bucket, None);
        action.with_prefix("my folder/");

        let url = action.sign(expires_in);
        let expected = "https://examplebucket.s3.amazonaws.com/?encoding-type=url&list-type=2&prefix=my%20folder%2F";

        // The unsigned URL must percent-encode the space as `%20`, never `+`, so
        // S3 interprets the prefix value correctly.
        assert_eq!(expected, url.as_str());
    }

    #[test]
    fn anonymous_max_keys_saturates_at_u16_max() {
        let expires_in = Duration::from_secs(86400);

        let endpoint = "https://s3.amazonaws.com".parse().unwrap();
        let bucket = Bucket::new(
            endpoint,
            UrlStyle::VirtualHost,
            "examplebucket",
            "us-east-1",
        )
        .unwrap();

        let mut action = ListObjectsV2::new(&bucket, None);
        action.with_max_keys(500);
        let url = action.sign(expires_in);
        let expected =
            "https://examplebucket.s3.amazonaws.com/?encoding-type=url&list-type=2&max-keys=500";
        assert_eq!(expected, url.as_str());

        // Some implementations (e.g. MinIO) echo `max-keys` back as `MaxKeys`,
        // which must fit in `ListObjectsV2Response::max_keys`.
        action.with_max_keys(usize::MAX);
        let url = action.sign(expires_in);
        let expected =
            "https://examplebucket.s3.amazonaws.com/?encoding-type=url&list-type=2&max-keys=65535";
        assert_eq!(expected, url.as_str());
    }

    #[test]
    fn parse() {
        let input = r#"<?xml version="1.0" encoding="UTF-8"?>
        <ListBucketResult xmlns="http://s3.amazonaws.com/doc/2006-03-01/">
            <Name>test</Name>
            <Prefix></Prefix>
            <KeyCount>3</KeyCount>
            <MaxKeys>4500</MaxKeys>
            <Delimiter></Delimiter>
            <IsTruncated>false</IsTruncated>
            <Contents>
                <Key>duck.jpg</Key>
                <LastModified>2020-12-01T20:43:11.794Z</LastModified>
                <ETag>"bfd537a51d15208163231b0711e0b1f3"</ETag>
                <Size>4274</Size>
                <Owner>
                    <ID></ID>
                    <DisplayName></DisplayName>
                </Owner>
                <StorageClass>STANDARD</StorageClass>
            </Contents>
            <Contents>
                <Key>idk.txt</Key>
                <LastModified>2020-12-05T08:23:52.215Z</LastModified>
                <ETag>"5927c5d64d94a5786f90003aa26d0159-1"</ETag>
                <Size>9</Size>
                <Owner>
                    <ID></ID>
                    <DisplayName></DisplayName>
                </Owner>
                <StorageClass>STANDARD</StorageClass>
            </Contents>
            <Contents>
                <Key>img.jpg</Key>
                <LastModified>2020-11-26T20:21:35.858Z</LastModified>
                <ETag>"f7dbec93a0932ccb4d0f4e512eb1a443"</ETag>
                <Size>41259</Size>
                <Owner>
                    <ID></ID>
                    <DisplayName></DisplayName>
                </Owner>
                <StorageClass>STANDARD</StorageClass>
            </Contents>
            <EncodingType>url</EncodingType>
        </ListBucketResult>
        "#;

        let parsed = ListObjectsV2::parse_response(input).unwrap();
        assert_eq!(parsed.contents.len(), 3);

        let item_1 = &parsed.contents[0];
        assert_eq!(
            item_1.etag.as_deref(),
            Some("\"bfd537a51d15208163231b0711e0b1f3\"")
        );
        assert_eq!(item_1.key, "duck.jpg");
        assert_eq!(
            item_1.last_modified,
            Some("2020-12-01T20:43:11.794Z".parse::<Timestamp>().unwrap())
        );
        assert!(item_1.owner.is_none());
        assert_eq!(item_1.size, Some(4274));
        assert_eq!(item_1.storage_class, Some("STANDARD".to_string()));

        let item_2 = &parsed.contents[1];
        assert_eq!(
            item_2.etag.as_deref(),
            Some("\"5927c5d64d94a5786f90003aa26d0159-1\"")
        );
        assert_eq!(item_2.key, "idk.txt");
        assert_eq!(
            item_2.last_modified,
            Some("2020-12-05T08:23:52.215Z".parse::<Timestamp>().unwrap())
        );
        assert!(item_2.owner.is_none());
        assert_eq!(item_2.size, Some(9));
        assert_eq!(item_2.storage_class, Some("STANDARD".to_string()));

        let item_3 = &parsed.contents[2];
        assert_eq!(
            item_3.etag.as_deref(),
            Some("\"f7dbec93a0932ccb4d0f4e512eb1a443\"")
        );
        assert_eq!(item_3.key, "img.jpg");
        assert_eq!(
            item_3.last_modified,
            Some("2020-11-26T20:21:35.858Z".parse::<Timestamp>().unwrap())
        );
        assert!(item_3.owner.is_none());
        assert_eq!(item_3.size, Some(41259));
        assert_eq!(item_3.storage_class, Some("STANDARD".to_string()));

        assert_eq!(parsed.max_keys, Some(4500));
        assert!(parsed.common_prefixes.is_empty());
        assert!(parsed.next_continuation_token.is_none());
        assert!(parsed.start_after.is_none());
    }

    #[test]
    fn parse_no_contents() {
        let input = r#"<?xml version="1.0" encoding="UTF-8"?>
        <ListBucketResult xmlns="http://s3.amazonaws.com/doc/2006-03-01/">
            <Name>test</Name>
            <Prefix></Prefix>
            <KeyCount>0</KeyCount>
            <MaxKeys>4500</MaxKeys>
            <Delimiter></Delimiter>
            <IsTruncated>false</IsTruncated>
            <EncodingType>url</EncodingType>
        </ListBucketResult>
        "#;

        let parsed = ListObjectsV2::parse_response(input).unwrap();
        assert_eq!(parsed.contents.is_empty(), true);

        assert_eq!(parsed.max_keys, Some(4500));
        assert!(parsed.common_prefixes.is_empty());
        assert!(parsed.next_continuation_token.is_none());
        assert!(parsed.start_after.is_none());
    }

    #[test]
    fn parse_optional_fields() {
        // The s3s crate leaves out the optional ETag
        let input = r#"<?xml version="1.0" encoding="UTF-8"?>
        <ListBucketResult xmlns="http://s3.amazonaws.com/doc/2006-03-01/">
            <Name>test</Name>
            <Prefix></Prefix>
            <KeyCount>2</KeyCount>
            <MaxKeys>1000</MaxKeys>
            <IsTruncated>false</IsTruncated>
            <Contents>
                <Key>duck.jpg</Key>
                <LastModified>2020-12-01T20:43:11.794Z</LastModified>
                <Size>4274</Size>
            </Contents>
            <Contents>
                <Key>idk.txt</Key>
            </Contents>
        </ListBucketResult>
        "#;

        let parsed = ListObjectsV2::parse_response(input).unwrap();
        assert_eq!(parsed.contents.len(), 2);

        let item_1 = &parsed.contents[0];
        assert_eq!(item_1.key, "duck.jpg");
        assert!(item_1.etag.is_none());
        assert_eq!(
            item_1.last_modified,
            Some("2020-12-01T20:43:11.794Z".parse::<Timestamp>().unwrap())
        );
        assert_eq!(item_1.size, Some(4274));

        let item_2 = &parsed.contents[1];
        assert_eq!(item_2.key, "idk.txt");
        assert!(item_2.etag.is_none());
        assert!(item_2.last_modified.is_none());
        assert!(item_2.size.is_none());
    }

    #[test]
    fn parse_url_encoded() {
        let input = r#"<?xml version="1.0" encoding="UTF-8"?>
        <ListBucketResult xmlns="http://s3.amazonaws.com/doc/2006-03-01/">
            <Name>test</Name>
            <Prefix></Prefix>
            <KeyCount>1</KeyCount>
            <MaxKeys>4500</MaxKeys>
            <Delimiter>/</Delimiter>
            <IsTruncated>false</IsTruncated>
            <Contents>
                <Key>100%25tamo%2Fduck.jpg</Key>
                <LastModified>2020-12-01T20:43:11.794Z</LastModified>
                <ETag>"bfd537a51d15208163231b0711e0b1f3"</ETag>
                <Size>4274</Size>
                <StorageClass>STANDARD</StorageClass>
            </Contents>
            <CommonPrefixes>
                <Prefix>my%20folder%2F</Prefix>
            </CommonPrefixes>
            <StartAfter>start%2Fafter</StartAfter>
            <EncodingType>url</EncodingType>
        </ListBucketResult>
        "#;

        let parsed = ListObjectsV2::parse_response(input).unwrap();
        assert_eq!(parsed.contents.len(), 1);
        assert_eq!(parsed.contents[0].key, "100%tamo/duck.jpg");

        assert_eq!(parsed.common_prefixes.len(), 1);
        assert_eq!(parsed.common_prefixes[0].prefix, "my folder/");

        assert_eq!(parsed.start_after.as_deref(), Some("start/after"));
        assert_eq!(parsed.encoding_type.as_deref(), Some("url"));
    }

    #[test]
    fn parse_url_encoded_plus_is_space() {
        // AWS S3 and MinIO encode a space as `+` and a literal `+` as `%2B`
        let input = r#"<?xml version="1.0" encoding="UTF-8"?>
        <ListBucketResult xmlns="http://s3.amazonaws.com/doc/2006-03-01/">
            <Name>test</Name>
            <Prefix></Prefix>
            <StartAfter>a+b.txt</StartAfter>
            <KeyCount>3</KeyCount>
            <MaxKeys>1000</MaxKeys>
            <Delimiter>/</Delimiter>
            <IsTruncated>false</IsTruncated>
            <Contents>
                <Key>a%2Bb.txt</Key>
                <LastModified>2020-12-01T20:43:11.794Z</LastModified>
                <ETag>"7621c71dae731ac4bc8217dabc0e1d30"</ETag>
                <Size>7</Size>
                <StorageClass>STANDARD</StorageClass>
            </Contents>
            <Contents>
                <Key>x%2By+z.txt</Key>
                <LastModified>2020-12-01T20:43:11.794Z</LastModified>
                <ETag>"2c434fcdb170dbff904de9928b52d4ce"</ETag>
                <Size>18</Size>
                <StorageClass>STANDARD</StorageClass>
            </Contents>
            <Contents>
                <Key>%C3%BCn%C3%AF+c%C3%B6d%C3%A9.txt</Key>
                <LastModified>2020-12-01T20:43:11.794Z</LastModified>
                <ETag>"8d9e23ea740613aaf0a561fa32a526f4"</ETag>
                <Size>16</Size>
                <StorageClass>STANDARD</StorageClass>
            </Contents>
            <CommonPrefixes>
                <Prefix>dir+name/</Prefix>
            </CommonPrefixes>
            <EncodingType>url</EncodingType>
        </ListBucketResult>
        "#;

        let parsed = ListObjectsV2::parse_response(input).unwrap();
        assert_eq!(parsed.contents.len(), 3);
        assert_eq!(parsed.contents[0].key, "a+b.txt");
        assert_eq!(parsed.contents[1].key, "x+y z.txt");
        assert_eq!(parsed.contents[2].key, "ünï cödé.txt");

        assert_eq!(parsed.common_prefixes.len(), 1);
        assert_eq!(parsed.common_prefixes[0].prefix, "dir name/");

        assert_eq!(parsed.start_after.as_deref(), Some("a b.txt"));
    }

    #[test]
    fn parse_not_url_encoded_is_left_untouched() {
        let input = r#"<?xml version="1.0" encoding="UTF-8"?>
        <ListBucketResult xmlns="http://s3.amazonaws.com/doc/2006-03-01/">
            <Name>test</Name>
            <Prefix></Prefix>
            <KeyCount>1</KeyCount>
            <MaxKeys>4500</MaxKeys>
            <Delimiter></Delimiter>
            <IsTruncated>false</IsTruncated>
            <Contents>
                <Key>100%25tamo.jpg</Key>
                <LastModified>2020-12-01T20:43:11.794Z</LastModified>
                <ETag>"bfd537a51d15208163231b0711e0b1f3"</ETag>
                <Size>4274</Size>
                <StorageClass>STANDARD</StorageClass>
            </Contents>
        </ListBucketResult>
        "#;

        let parsed = ListObjectsV2::parse_response(input).unwrap();
        assert_eq!(parsed.contents.len(), 1);
        // No `EncodingType` in the response, so the key is left as-is.
        assert_eq!(parsed.contents[0].key, "100%25tamo.jpg");
        assert!(parsed.encoding_type.is_none());
    }

    /// A page of a listing, with `continuation` after its contents
    fn page(is_truncated: bool, continuation: &str) -> String {
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
        <ListBucketResult xmlns="http://s3.amazonaws.com/doc/2006-03-01/">
            <Name>test</Name>
            <Prefix></Prefix>
            <KeyCount>1</KeyCount>
            <MaxKeys>1</MaxKeys>
            <IsTruncated>{is_truncated}</IsTruncated>
            <Contents>
                <Key>duck.jpg</Key>
                <LastModified>2020-12-01T20:43:11.794Z</LastModified>
                <ETag>"bfd537a51d15208163231b0711e0b1f3"</ETag>
                <Size>4274</Size>
                <StorageClass>STANDARD</StorageClass>
            </Contents>
            {continuation}
        </ListBucketResult>
        "#
        )
    }

    #[test]
    fn parse_truncated() {
        let input = page(
            true,
            "<NextContinuationToken>1ueGcxLPRx1Tr/XYExHnhbYLgveDs2J/wm36Hy4vbOwM=</NextContinuationToken>",
        );

        let parsed = ListObjectsV2::parse_response(&input).unwrap();
        assert_eq!(parsed.contents.len(), 1);
        assert_eq!(
            parsed.next_continuation_token.as_deref(),
            Some("1ueGcxLPRx1Tr/XYExHnhbYLgveDs2J/wm36Hy4vbOwM=")
        );
    }

    #[test]
    fn parse_truncated_without_continuation_token() {
        for continuation in [
            // Servers without `ListObjectsV2`, like old versions of Ceph,
            // answer with a page of `ListObjects`
            "<NextMarker>duck.jpg</NextMarker>",
            "<NextContinuationToken></NextContinuationToken>",
        ] {
            let err = ListObjectsV2::parse_response(&page(true, continuation)).unwrap_err();
            assert_eq!(
                err,
                instant_xml::Error::MissingValue("ListObjectsV2Response::next_continuation_token"),
                "{continuation}"
            );
        }
    }

    #[test]
    fn parse_not_truncated_ignores_continuation_token() {
        for continuation in [
            "<NextContinuationToken/>",
            "<NextContinuationToken></NextContinuationToken>",
            "<NextContinuationToken>1ueGcxLPRx1Tr/XYExHnhbYLgveDs2J/wm36Hy4vbOwM=</NextContinuationToken>",
        ] {
            let parsed = ListObjectsV2::parse_response(&page(false, continuation)).unwrap();
            assert_eq!(parsed.contents.len(), 1);
            assert!(parsed.next_continuation_token.is_none(), "{continuation}");
        }
    }
}
