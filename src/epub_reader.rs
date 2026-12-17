use epub::doc::EpubDoc;
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EpubBlock {
    Heading1(String),
    Heading2(String),
    Paragraph(String),
}

#[derive(Debug, Clone)]
pub struct EpubChapter {
    pub blocks: Vec<EpubBlock>,
}

#[derive(Debug, Clone)]
pub struct EpubBook {
    pub title: String,
    pub chapters: Vec<EpubChapter>,
}

impl EpubBook {
    pub fn load(path: &Path) -> Result<Self, String> {
        let mut doc = EpubDoc::new(path).map_err(|e| format!("Error al abrir el EPUB: {e}"))?;

        let title = doc
            .mdata("title")
            .map(|m| m.value.clone())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| {
                path.file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("E-book")
                    .to_string()
            });

        let num_chapters = doc.get_num_chapters();
        let mut chapters = Vec::new();

        for i in 0..num_chapters {
            if doc.set_current_chapter(i) {
                if let Some((html, _mime)) = doc.get_current_str() {
                    let blocks = parse_xhtml_to_blocks(&html);
                    if !blocks.is_empty() {
                        chapters.push(EpubChapter { blocks });
                    }
                }
            }
        }

        if chapters.is_empty() {
            return Err("El archivo EPUB no contiene capítulos legibles.".to_string());
        }

        Ok(Self { title, chapters })
    }
}

fn decode_entities(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();

    while let Some(c) = chars.next() {
        if c == '&' {
            let mut entity = String::new();
            let mut found_semi = false;
            while let Some(&nc) = chars.peek() {
                if nc == ';' {
                    chars.next();
                    found_semi = true;
                    break;
                }
                if nc.is_whitespace() || entity.len() > 12 {
                    break;
                }
                entity.push(nc);
                chars.next();
            }

            if found_semi {
                match entity.as_str() {
                    "amp" => out.push('&'),
                    "lt" => out.push('<'),
                    "gt" => out.push('>'),
                    "quot" => out.push('"'),
                    "apos" => out.push('\''),
                    "nbsp" => out.push(' '),
                    "mdash" => out.push('—'),
                    "ndash" => out.push('–'),
                    "hellip" => out.push('…'),
                    "laquo" => out.push('«'),
                    "raquo" => out.push('»'),
                    s if s.starts_with("#x") || s.starts_with("#X") => {
                        if let Ok(code) = u32::from_str_radix(&s[2..], 16) {
                            if let Some(ch) = char::from_u32(code) {
                                out.push(ch);
                            }
                        }
                    }
                    s if s.starts_with('#') => {
                        if let Ok(code) = s[1..].parse::<u32>() {
                            if let Some(ch) = char::from_u32(code) {
                                out.push(ch);
                            }
                        }
                    }
                    _ => {
                        out.push('&');
                        out.push_str(&entity);
                        out.push(';');
                    }
                }
            } else {
                out.push('&');
                out.push_str(&entity);
            }
        } else {
            out.push(c);
        }
    }

    out
}

fn normalize_ws(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut last_space = true;
    for ch in s.chars() {
        if ch.is_whitespace() {
            if !last_space {
                out.push(' ');
                last_space = true;
            }
        } else {
            out.push(ch);
            last_space = false;
        }
    }
    out.trim().to_string()
}

pub fn parse_xhtml_to_blocks(html: &str) -> Vec<EpubBlock> {
    let mut blocks = Vec::new();
    let mut current_text = String::new();
    let mut current_kind: u8 = 0; // 0 = paragraph, 1 = h1, 2 = h2
    let mut skip_depth: usize = 0;

    let flush = |blocks: &mut Vec<EpubBlock>, text: &mut String, kind: u8| {
        let cleaned = normalize_ws(&decode_entities(text));
        text.clear();
        if !cleaned.is_empty() {
            match kind {
                1 => blocks.push(EpubBlock::Heading1(cleaned)),
                2 => blocks.push(EpubBlock::Heading2(cleaned)),
                _ => blocks.push(EpubBlock::Paragraph(cleaned)),
            }
        }
    };

    let bytes = html.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'<' {
            if let Some(rel_end) = html[i..].find('>') {
                let raw_tag = &html[i + 1..i + rel_end];
                i += rel_end + 1;

                let trimmed = raw_tag.trim();
                if trimmed.is_empty() || trimmed.starts_with('!') || trimmed.starts_with('?') {
                    continue;
                }

                let is_closing = trimmed.starts_with('/');
                let tag_body = if is_closing { &trimmed[1..] } else { trimmed };
                let tag_name = tag_body
                    .split(|c: char| c.is_whitespace() || c == '/')
                    .next()
                    .unwrap_or("")
                    .to_ascii_lowercase();

                if matches!(tag_name.as_str(), "head" | "style" | "script" | "title") {
                    if is_closing {
                        skip_depth = skip_depth.saturating_sub(1);
                    } else if !trimmed.ends_with('/') {
                        skip_depth += 1;
                    }
                    continue;
                }

                if skip_depth > 0 {
                    continue;
                }

                match tag_name.as_str() {
                    "h1" => {
                        flush(&mut blocks, &mut current_text, current_kind);
                        current_kind = if is_closing { 0 } else { 1 };
                    }
                    "h2" | "h3" | "h4" | "h5" | "h6" => {
                        flush(&mut blocks, &mut current_text, current_kind);
                        current_kind = if is_closing { 0 } else { 2 };
                    }
                    "p" | "div" | "li" | "blockquote" | "section" | "article" => {
                        flush(&mut blocks, &mut current_text, current_kind);
                        current_kind = 0;
                    }
                    "br" => {
                        current_text.push('\n');
                    }
                    _ => {}
                }
            } else {
                break;
            }
        } else {
            let next_tag = html[i..].find('<').map(|p| i + p).unwrap_or(bytes.len());
            if skip_depth == 0 {
                current_text.push_str(&html[i..next_tag]);
            }
            i = next_tag;
        }
    }

    flush(&mut blocks, &mut current_text, current_kind);
    blocks
}
