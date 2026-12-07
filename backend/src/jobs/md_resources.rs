use std::collections::{HashMap, HashSet};

use reqwest::Url;
use serde::Serialize;

use crate::validate;

const MEDIA_EXTENSIONS: &[&str] = &[
    "png", "jpg", "jpeg", "webp", "gif", "avif", "jxl", "svg", "mp3", "m4a", "ogg", "opus", "mp4",
    "webm",
];

const FILE_EXTENSIONS: &[&str] = &["pdf", "zip", "gz", "txt"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ResourceKind {
    Image,
    File,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ExternalResource {
    pub url: String,
    pub kind: ResourceKind,
    pub suggested_filename: String,
}

struct Candidate<'a> {
    position: usize,
    url: &'a str,
    parsed: Url,
    kind: ResourceKind,
}

pub struct MdResources;

impl MdResources {
    pub fn extract(content: &str) -> Vec<ExternalResource> {
        let mut candidates = Vec::new();

        Self::scan_markdown_res(content, &mut candidates);
        Self::scan_html_res(content, &mut candidates);
        candidates.sort_by_key(|candidate| candidate.position);

        let mut seen = HashSet::new();
        candidates
            .into_iter()
            .filter(|candidate| seen.insert(candidate.url))
            .map(|candidate| ExternalResource {
                url: candidate.url.to_owned(),
                kind: candidate.kind,
                suggested_filename: Self::suggested_filename(&candidate.parsed),
            })
            .collect()
    }

    pub fn rewrite(content: &str, downloaded: &HashMap<String, String>) -> String {
        let mut replacements: Vec<(usize, usize, &str)> = Vec::new();

        Self::scan_markdown_destinations(content, |_, start, end, url| {
            if let Some(filename) = downloaded.get(Self::trim_url_token(url)) {
                replacements.push((start, end, filename));
            }
        });
        Self::scan_html_srcs(content, |start, end, url| {
            if let Some(filename) = downloaded.get(Self::trim_url_token(url)) {
                replacements.push((start, end, filename));
            }
        });

        replacements.sort_by_key(|(start, _, _)| *start);
        let mut result = String::with_capacity(content.len());
        let mut position = 0;
        for (start, end, replacement) in replacements {
            if start < position {
                continue;
            }
            result.push_str(&content[position..start]);
            result.push_str(replacement);
            position = end;
        }
        result.push_str(&content[position..]);
        result
    }

    fn scan_markdown_res<'a>(markdown: &'a str, candidates: &mut Vec<Candidate<'a>>) {
        Self::scan_markdown_destinations(markdown, |close_bracket, start, _, raw_url| {
            let Some((url, parsed)) = Self::parse_external_url(raw_url) else {
                return;
            };

            let opening_bracket = markdown[..close_bracket + 1].rfind('[');
            let is_image = opening_bracket
                .is_some_and(|position| position > 0 && markdown.as_bytes()[position - 1] == b'!');
            let is_linked_image = opening_bracket
                .is_some_and(|position| markdown[position..close_bracket].contains("!["));

            let ext = Self::path_extension(&parsed);
            let kind = if is_image {
                ResourceKind::Image
            } else if is_linked_image {
                if ext.is_some_and(Self::is_image_media_extension) {
                    ResourceKind::Image
                } else {
                    ResourceKind::File
                }
            } else if let Some(ext) = ext
                && Self::is_known_resource_extension(ext)
            {
                if Self::is_image_media_extension(ext) {
                    ResourceKind::Image
                } else {
                    ResourceKind::File
                }
            } else {
                return;
            };

            candidates.push(Candidate {
                position: start,
                url,
                parsed,
                kind,
            });
        });
    }

    fn scan_html_res<'a>(markdown: &'a str, candidates: &mut Vec<Candidate<'a>>) {
        Self::scan_html_srcs(markdown, |start, _, raw_url| {
            if let Some((url, parsed)) = Self::parse_external_url(raw_url) {
                candidates.push(Candidate {
                    position: start,
                    url,
                    parsed,
                    kind: ResourceKind::Image,
                });
            }
        });
    }

    fn scan_markdown_destinations<'a>(
        markdown: &'a str,
        mut on_match: impl FnMut(usize, usize, usize, &'a str),
    ) {
        let bytes = markdown.as_bytes();
        let mut position = 0;

        while position + 1 < bytes.len() {
            if bytes[position] == b']' && bytes[position + 1] == b'(' {
                let close_bracket = position;
                let mut start = position + 2;
                while start < bytes.len() && bytes[start].is_ascii_whitespace() {
                    start += 1;
                }

                if start < bytes.len() && bytes[start] == b'<' {
                    start += 1;
                    if let Some(relative_end) = markdown[start..].find('>') {
                        let end = start + relative_end;
                        on_match(close_bracket, start, end, &markdown[start..end]);
                        position = end + 1;
                        continue;
                    }
                } else if start < bytes.len() {
                    let mut end = start;
                    let mut paren_depth = 0usize;
                    while end < bytes.len() && !bytes[end].is_ascii_whitespace() {
                        match bytes[end] {
                            b'(' => paren_depth += 1,
                            b')' => {
                                if paren_depth == 0 {
                                    break;
                                }
                                paren_depth -= 1;
                            }
                            _ => {}
                        }
                        end += 1;
                    }
                    if end > start {
                        on_match(close_bracket, start, end, &markdown[start..end]);
                        position = end;
                        continue;
                    }
                }
            }
            position += 1;
        }
    }

    fn scan_html_srcs<'a>(markdown: &'a str, mut on_match: impl FnMut(usize, usize, &'a str)) {
        let bytes = markdown.as_bytes();
        let mut position = 0;

        while position < bytes.len() {
            let Some(tag_offset) = Self::find_ascii_case_insensitive(&bytes[position..], b"<img")
            else {
                break;
            };
            let tag_start = position + tag_offset;
            let after_tag_name = bytes.get(tag_start + 4).copied();
            if !after_tag_name
                .is_some_and(|byte| byte.is_ascii_whitespace() || byte == b'>' || byte == b'/')
            {
                position = tag_start + 4;
                continue;
            }

            let Some(tag_end) = Self::find_html_tag_end(markdown, tag_start + 4) else {
                break;
            };
            let tag = &markdown[tag_start..tag_end];

            if let Some((start, end)) = Self::find_html_src_value(tag) {
                let absolute_start = tag_start + start;
                let absolute_end = tag_start + end;
                on_match(
                    absolute_start,
                    absolute_end,
                    &markdown[absolute_start..absolute_end],
                );
            }
            position = tag_end;
        }
    }

    fn find_html_tag_end(markdown: &str, mut position: usize) -> Option<usize> {
        let bytes = markdown.as_bytes();
        let mut quote: Option<u8> = None;
        while position < bytes.len() {
            let byte = bytes[position];
            match quote {
                Some(active) if byte == active => quote = None,
                Some(_) => {}
                None if byte == b'"' || byte == b'\'' => quote = Some(byte),
                None if byte == b'>' => return Some(position + 1),
                None => {}
            }
            position += 1;
        }
        None
    }

    fn find_ascii_case_insensitive(haystack: &[u8], needle: &[u8]) -> Option<usize> {
        haystack
            .windows(needle.len())
            .position(|window| window.eq_ignore_ascii_case(needle))
    }

    fn find_html_src_value(tag: &str) -> Option<(usize, usize)> {
        let bytes = tag.as_bytes();
        let mut position = 0;

        while position < bytes.len() {
            let src_offset = Self::find_ascii_case_insensitive(&bytes[position..], b"src")?;
            let attribute = position + src_offset;
            let before = tag[..attribute].chars().next_back();
            let after = bytes.get(attribute + 3).copied();
            if before.is_some_and(|character| character.is_ascii_alphanumeric() || character == '-')
                || after.is_some_and(|byte| {
                    byte.is_ascii_alphanumeric() || byte == b'-' || byte == b':'
                })
            {
                position = attribute + 3;
                continue;
            }

            let mut value_start = attribute + 3;
            while value_start < bytes.len() && bytes[value_start].is_ascii_whitespace() {
                value_start += 1;
            }
            if bytes.get(value_start) != Some(&b'=') {
                position = attribute + 3;
                continue;
            }
            value_start += 1;
            while value_start < bytes.len() && bytes[value_start].is_ascii_whitespace() {
                value_start += 1;
            }

            if let Some(&quote) = bytes.get(value_start)
                && (quote == b'"' || quote == b'\'')
            {
                let content_start = value_start + 1;
                if let Some(relative_end) = tag[content_start..].find(char::from(quote)) {
                    let content_end = content_start + relative_end;
                    return Some((content_start, content_end));
                }
            } else {
                let content_start = value_start;
                let mut content_end = content_start;
                while content_end < bytes.len()
                    && !bytes[content_end].is_ascii_whitespace()
                    && bytes[content_end] != b'>'
                {
                    content_end += 1;
                }
                if content_end > content_start {
                    return Some((content_start, content_end));
                }
            }
            position = attribute + 3;
        }
        None
    }

    fn trim_url_token(url: &str) -> &str {
        url.trim()
            .trim_matches(|character| character == '<' || character == '>')
    }

    fn parse_external_url(url: &str) -> Option<(&str, Url)> {
        let trimmed = Self::trim_url_token(url);
        if trimmed.is_empty() {
            return None;
        }
        let parsed = Url::parse(trimmed).ok()?;
        matches!(parsed.scheme(), "http" | "https").then_some((trimmed, parsed))
    }

    fn path_extension(parsed: &Url) -> Option<&str> {
        let last_segment = parsed.path_segments()?.next_back()?;
        let (_, extension) = last_segment.rsplit_once('.')?;
        (!extension.is_empty()).then_some(extension)
    }

    fn is_image_media_extension(extension: &str) -> bool {
        MEDIA_EXTENSIONS
            .iter()
            .any(|candidate| extension.eq_ignore_ascii_case(candidate))
    }

    fn is_known_resource_extension(extension: &str) -> bool {
        Self::is_image_media_extension(extension)
            || FILE_EXTENSIONS
                .iter()
                .any(|candidate| extension.eq_ignore_ascii_case(candidate))
    }

    pub fn suggested_filename_for_url(url: &str) -> String {
        Url::parse(url)
            .map(|parsed| Self::suggested_filename(&parsed))
            .unwrap_or_else(|_| "download".to_owned())
    }

    fn suggested_filename(parsed: &Url) -> String {
        let filename = parsed
            .path_segments()
            .and_then(|mut segments| segments.next_back())
            .filter(|name| !name.is_empty())
            .map(Self::percent_decode)
            .unwrap_or_else(|| "download".to_owned());

        validate::sanitize_attachment_filename(&filename)
    }

    fn percent_decode(value: &str) -> String {
        let bytes = value.as_bytes();
        let mut decoded = Vec::with_capacity(bytes.len());
        let mut position = 0;
        while position < bytes.len() {
            if bytes[position] == b'%'
                && position + 2 < bytes.len()
                && let (Some(high), Some(low)) = (
                    (bytes[position + 1] as char).to_digit(16),
                    (bytes[position + 2] as char).to_digit(16),
                )
            {
                decoded.push(((high << 4) | low) as u8);
                position += 3;
            } else {
                decoded.push(bytes[position]);
                position += 1;
            }
        }
        String::from_utf8_lossy(&decoded).into_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn extract(markdown: &str) -> Vec<ExternalResource> {
        MdResources::extract(markdown)
    }

    fn rewrite(markdown: &str, downloaded: &HashMap<String, String>) -> String {
        MdResources::rewrite(markdown, downloaded)
    }

    #[test]
    fn extracts_markdown_and_html_images_and_files() {
        let markdown = r#"
![alt](https://example.com/a.png)
![title](https://example.com/b.jpg "cover")
<img class="hero" src="https://example.com/c.webp" alt="hero">
[Document](https://example.com/files/report.pdf?download=1)
[Archive](https://example.com/archive.tar.gz#top)
[Website](https://example.com/article)
[Wiki](https://en.wikipedia.org/wiki/File_(test).png)
"#;
        let resources = extract(markdown);
        assert_eq!(
            resources,
            vec![
                ExternalResource {
                    url: "https://example.com/a.png".to_owned(),
                    kind: ResourceKind::Image,
                    suggested_filename: "a.png".to_owned(),
                },
                ExternalResource {
                    url: "https://example.com/b.jpg".to_owned(),
                    kind: ResourceKind::Image,
                    suggested_filename: "b.jpg".to_owned(),
                },
                ExternalResource {
                    url: "https://example.com/c.webp".to_owned(),
                    kind: ResourceKind::Image,
                    suggested_filename: "c.webp".to_owned(),
                },
                ExternalResource {
                    url: "https://example.com/files/report.pdf?download=1".to_owned(),
                    kind: ResourceKind::File,
                    suggested_filename: "report.pdf".to_owned(),
                },
                ExternalResource {
                    url: "https://example.com/archive.tar.gz#top".to_owned(),
                    kind: ResourceKind::File,
                    suggested_filename: "archive.tar.gz".to_owned(),
                },
                ExternalResource {
                    url: "https://en.wikipedia.org/wiki/File_(test).png".to_owned(),
                    kind: ResourceKind::Image,
                    suggested_filename: "File__test_.png".to_owned(),
                },
            ]
        );
    }

    #[test]
    fn deduplicates_in_first_seen_order_including_linked_images() {
        let markdown = r#"
[![alt](https://example.com/photo.jpg)](https://example.com/full/photo.jpg)
![again](https://example.com/photo.jpg)
<img src='https://example.com/photo.jpg'>
[file](https://example.com/a.pdf)
"#;
        let resources = extract(markdown);
        assert_eq!(
            resources
                .iter()
                .map(|resource| resource.url.as_str())
                .collect::<Vec<_>>(),
            vec![
                "https://example.com/photo.jpg",
                "https://example.com/full/photo.jpg",
                "https://example.com/a.pdf",
            ]
        );
    }

    #[test]
    fn handles_unicode_html_attributes_and_non_http_urls() {
        let markdown = r#"
İstanbul ẞ <IMG alt="a > b" data-src="https://example.com/ignored.png" SRC=https://example.com/unquoted.png>
<image src="https://example.com/not-img.png">
<img src=" https://example.com/spaced.png ">
![data](data:image/png;base64,AAAA)
![local](./local.png)
[ftp](ftp://example.com/file.zip)
"#;
        let resources = extract(markdown);
        assert_eq!(
            resources
                .iter()
                .map(|resource| resource.url.as_str())
                .collect::<Vec<_>>(),
            vec![
                "https://example.com/unquoted.png",
                "https://example.com/spaced.png",
            ]
        );
    }

    #[test]
    fn sanitizes_suggested_filenames() {
        let markdown = r#"
![encoded](https://example.com/my%20file%2B1.png)
![root](https://example.com/)
![reserved](https://example.com/metadata.json)
"#;
        let resources = extract(markdown);
        assert_eq!(
            resources
                .iter()
                .map(|resource| resource.suggested_filename.as_str())
                .collect::<Vec<_>>(),
            vec!["my_file_1.png", "download", "download"]
        );
    }

    #[test]
    fn rewrites_downloaded_resources_and_preserves_failures() {
        let markdown = r#"![one](https://example.com/a.png)
[Document](https://example.com/report.pdf)
[![linked](https://example.com/b.jpg)](https://example.com/b.jpg)
<img src="https://example.com/c.webp">"#;
        let downloaded = HashMap::from([
            (
                "https://example.com/a.png".to_owned(),
                "a-local.png".to_owned(),
            ),
            (
                "https://example.com/report.pdf".to_owned(),
                "report.pdf".to_owned(),
            ),
        ]);

        let rewritten = rewrite(markdown, &downloaded);
        assert_eq!(
            rewritten,
            "![one](a-local.png)\n[Document](report.pdf)\n[![linked](https://example.com/b.jpg)](https://example.com/b.jpg)\n<img src=\"https://example.com/c.webp\">"
        );
    }

    #[test]
    fn rewrites_markdown_and_html_variants() {
        let downloaded = HashMap::from([
            ("https://example.com/a.png".to_owned(), "a.png".to_owned()),
            (
                "https://example.com/photo.jpg".to_owned(),
                "photo.jpg".to_owned(),
            ),
        ]);
        let cases = [
            (
                r#"<img src='https://example.com/a.png'>"#,
                r#"<img src='a.png'>"#,
            ),
            (
                r#"<IMG SRC=" https://example.com/a.png ">"#,
                r#"<IMG SRC="a.png">"#,
            ),
            (
                r#"<img src=https://example.com/a.png>"#,
                r#"<img src=a.png>"#,
            ),
            (
                r#"![alt](<https://example.com/a.png>)"#,
                r#"![alt](<a.png>)"#,
            ),
            (
                r#"[![alt](https://example.com/photo.jpg)](https://example.com/photo.jpg)"#,
                r#"[![alt](photo.jpg)](photo.jpg)"#,
            ),
        ];

        for (input, expected) in cases {
            assert_eq!(rewrite(input, &downloaded), expected);
        }
    }
}
