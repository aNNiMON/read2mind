use std::{collections::HashSet, fs, io::Cursor, path::Path, time::Duration};

use axum::body::Bytes;
use reqwest::{
    Client,
    header::{CONTENT_TYPE, HeaderValue, REFERER, USER_AGENT},
};

use crate::validate;

const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(30);
const BROWSER_USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

#[derive(Debug, Clone)]
pub struct DownloadedFile {
    pub bytes: Bytes,
    pub content_type: Option<String>,
}

pub struct DownloadJob {
    pub client: Client,
    pub url: String,
    pub referer: Option<String>,
}

impl DownloadJob {
    pub fn new(client: Client, url: String) -> Self {
        Self {
            client,
            url,
            referer: None,
        }
    }

    pub fn with_referer(mut self, referer: Option<String>) -> Self {
        self.referer = referer;
        self
    }

    pub async fn run(&self) -> Result<Cursor<Bytes>, String> {
        let downloaded = self.download().await?;
        Ok(Cursor::new(downloaded.bytes))
    }

    pub async fn download(&self) -> Result<DownloadedFile, String> {
        self.download_with_limit(validate::MAX_ATTACHMENT_SIZE)
            .await
    }

    async fn download_with_limit(&self, max_size: usize) -> Result<DownloadedFile, String> {
        let mut request = self
            .client
            .get(&self.url)
            .timeout(DOWNLOAD_TIMEOUT)
            .header(USER_AGENT, BROWSER_USER_AGENT);

        if let Some(referer) = self
            .referer
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            && let Ok(header_value) = HeaderValue::from_str(referer)
        {
            request = request.header(REFERER, header_value);
        }

        let response = request
            .send()
            .await
            .map_err(|e| format!("download {}: {}", self.url, e))?
            .error_for_status()
            .map_err(|e| format!("download {}: {}", self.url, e))?;

        let content_type = response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .map(ToOwned::to_owned);

        if let Some(len) = response.content_length()
            && len > max_size as u64
        {
            return Err(format!(
                "download {}: file size {} exceeds maximum allowed {} bytes",
                self.url, len, max_size
            ));
        }

        let mut buffer = Vec::new();
        let mut response = response;
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|e| format!("bytes {}: {}", self.url, e))?
        {
            if buffer.len().saturating_add(chunk.len()) > max_size {
                return Err(format!(
                    "download {}: file size exceeds maximum allowed {} bytes",
                    self.url, max_size
                ));
            }
            buffer.extend_from_slice(&chunk);
        }

        Ok(DownloadedFile {
            bytes: Bytes::from(buffer),
            content_type,
        })
    }
}

pub fn infer_extension_from_content_type(content_type: &str) -> Option<&'static str> {
    let mime = content_type.split(';').next()?.trim().to_ascii_lowercase();

    match mime.as_str() {
        "image/jpeg" | "image/jpg" => Some("jpg"),
        "image/png" => Some("png"),
        "image/webp" => Some("webp"),
        "image/gif" => Some("gif"),
        "image/avif" => Some("avif"),
        "image/jxl" => Some("jxl"),
        "image/svg+xml" => Some("svg"),
        "audio/mpeg" | "audio/mp3" => Some("mp3"),
        "audio/mp4" | "audio/x-m4a" => Some("m4a"),
        "audio/ogg" => Some("ogg"),
        "audio/opus" => Some("opus"),
        "video/mp4" => Some("mp4"),
        "video/webm" => Some("webm"),
        "application/pdf" => Some("pdf"),
        "application/zip" | "application/x-zip-compressed" => Some("zip"),
        "application/gzip" | "application/x-gzip" => Some("gz"),
        "text/plain" => Some("txt"),
        "application/json" => Some("json"),
        _ => None,
    }
}

pub fn apply_content_type_extension(filename: &str, content_type: Option<&str>) -> String {
    let has_extension = Path::new(filename)
        .extension()
        .is_some_and(|ext| !ext.is_empty());
    if has_extension {
        return filename.to_owned();
    }

    if let Some(ext) = content_type.and_then(infer_extension_from_content_type) {
        format!("{filename}.{ext}")
    } else {
        filename.to_owned()
    }
}

pub fn resolve_filename_collision(filename: &str, existing: &HashSet<String>) -> String {
    let exists = |candidate: &str| {
        existing
            .iter()
            .any(|entry| entry.eq_ignore_ascii_case(candidate))
    };

    if !exists(filename) {
        return filename.to_owned();
    }

    let path = Path::new(filename);
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or(filename);
    let ext = path.extension().and_then(|e| e.to_str());

    let mut counter = 1usize;
    loop {
        let candidate = match ext {
            Some(ext) if !ext.is_empty() => format!("{stem}_{counter}.{ext}"),
            _ => format!("{stem}_{counter}"),
        };
        if !exists(&candidate) {
            return candidate;
        }
        counter += 1;
    }
}

pub fn resolve_filename_collision_in_dir(filename: &str, dir: &Path) -> std::io::Result<String> {
    let mut existing = HashSet::new();
    if dir.exists() {
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            if let Some(name) = entry.file_name().to_str() {
                existing.insert(name.to_owned());
            }
        }
    }
    Ok(resolve_filename_collision(filename, &existing))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };

    #[test]
    fn infers_extensions_from_content_type() {
        assert_eq!(
            infer_extension_from_content_type("image/webp"),
            Some("webp")
        );
        assert_eq!(
            infer_extension_from_content_type("Image/JPEG; charset=utf-8"),
            Some("jpg")
        );
        assert_eq!(
            infer_extension_from_content_type("image/svg+xml"),
            Some("svg")
        );
        assert_eq!(
            infer_extension_from_content_type("application/pdf"),
            Some("pdf")
        );
        assert_eq!(infer_extension_from_content_type("text/html"), None);
    }

    #[test]
    fn applies_extension_only_when_missing() {
        assert_eq!(
            apply_content_type_extension("avatar", Some("image/webp")),
            "avatar.webp"
        );
        assert_eq!(
            apply_content_type_extension("photo.png", Some("image/jpeg")),
            "photo.png"
        );
        assert_eq!(
            apply_content_type_extension("download", Some("application/octet-stream")),
            "download"
        );
    }

    #[test]
    fn resolves_filename_collisions() {
        let mut existing = HashSet::from([
            "image.png".to_owned(),
            "image_1.png".to_owned(),
            "download".to_owned(),
        ]);

        assert_eq!(
            resolve_filename_collision("other.png", &existing),
            "other.png"
        );
        assert_eq!(
            resolve_filename_collision("image.png", &existing),
            "image_2.png"
        );
        assert_eq!(
            resolve_filename_collision("IMAGE.PNG", &existing),
            "IMAGE_2.PNG"
        );
        assert_eq!(
            resolve_filename_collision("download", &existing),
            "download_1"
        );

        existing.insert("download_1".to_owned());
        assert_eq!(
            resolve_filename_collision("download", &existing),
            "download_2"
        );
    }

    #[test]
    fn resolves_filename_collisions_in_directory() {
        let dir = std::env::temp_dir().join(format!(
            "read2mind_download_collision_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("pic.jpg"), b"1").unwrap();
        fs::write(dir.join("pic_1.jpg"), b"2").unwrap();

        let resolved = resolve_filename_collision_in_dir("pic.jpg", &dir).unwrap();
        assert_eq!(resolved, "pic_2.jpg");

        let _ = fs::remove_dir_all(&dir);
    }

    async fn spawn_mock_server(
        response: &'static [u8],
    ) -> (String, tokio::task::JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut req_buf = [0u8; 2048];
            let n = socket.read(&mut req_buf).await.unwrap_or(0);
            let req_str = String::from_utf8_lossy(&req_buf[..n]).to_string();
            let _ = socket.write_all(response).await;
            let _ = socket.shutdown().await;
            req_str
        });
        (format!("http://{addr}/file"), handle)
    }

    #[tokio::test]
    async fn download_sends_headers_and_returns_body_and_content_type() {
        let (url, handle) = spawn_mock_server(
            b"HTTP/1.1 200 OK\r\nContent-Type: image/webp\r\nContent-Length: 4\r\nConnection: close\r\n\r\nRIFF",
        )
        .await;

        let job = DownloadJob::new(Client::new(), url)
            .with_referer(Some("https://example.com/article".to_owned()));
        let downloaded = job.download().await.unwrap();
        let raw_req = handle.await.unwrap();

        assert_eq!(downloaded.bytes.as_ref(), b"RIFF");
        assert_eq!(downloaded.content_type.as_deref(), Some("image/webp"));
        assert!(raw_req.contains("user-agent: Mozilla/5.0"));
        assert!(raw_req.contains("referer: https://example.com/article"));
    }

    #[tokio::test]
    async fn download_fails_on_http_error_status() {
        let (url, _handle) = spawn_mock_server(
            b"HTTP/1.1 403 Forbidden\r\nContent-Type: text/html\r\nContent-Length: 9\r\nConnection: close\r\n\r\nForbidden",
        )
        .await;

        let job = DownloadJob::new(Client::new(), url);
        let err = job.download().await.unwrap_err();
        assert!(err.contains("403"), "unexpected error: {err}");
    }

    #[tokio::test]
    async fn download_rejects_oversized_content_length_and_streaming_body() {
        let (url_cl, _h1) = spawn_mock_server(
            b"HTTP/1.1 200 OK\r\nContent-Length: 999999999\r\nConnection: close\r\n\r\n",
        )
        .await;
        let job = DownloadJob::new(Client::new(), url_cl);
        let err = job.download_with_limit(100).await.unwrap_err();
        assert!(
            err.contains("exceeds maximum allowed"),
            "unexpected error: {err}"
        );

        let (url_stream, _h2) =
            spawn_mock_server(b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n0123456789abcdef")
                .await;
        let job = DownloadJob::new(Client::new(), url_stream);
        let err = job.download_with_limit(10).await.unwrap_err();
        assert!(
            err.contains("exceeds maximum allowed"),
            "unexpected error: {err}"
        );
    }
}
