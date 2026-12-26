//! HTML generation consumes the common model; this module has no framework types.
use markdown_model::{
    Alignment, Block, BlockKind, Document, Inline, InlineKind, ListKind, TableCell, TaskState,
    plain_text,
};
use mira_core::{Anchor, Destination, ImageFormat, Revision, RootRelativePath, resolve};
use std::fmt::Write;

fn encode(input: &str) -> String {
    percent_encoding::utf8_percent_encode(input, percent_encoding::NON_ALPHANUMERIC).to_string()
}

pub(crate) fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}
pub(crate) fn render(document: &Document, path: &RootRelativePath, revision: Revision) -> String {
    let mut renderer = Html {
        document,
        path,
        revision,
        out: String::new(),
    };
    renderer.blocks(document.blocks());
    renderer.out
}
struct Html<'a> {
    document: &'a Document,
    path: &'a RootRelativePath,
    revision: Revision,
    out: String,
}
impl Html<'_> {
    fn blocks(&mut self, blocks: &[Block]) {
        for block in blocks {
            match block.kind() {
                BlockKind::Paragraph(c) => {
                    self.out.push_str("<p>");
                    self.inlines(c);
                    self.out.push_str("</p>\n");
                }
                BlockKind::Heading { level, id, content } => {
                    let _ = write!(self.out, "<h{level} id=\"{}\">", escape(id.as_str()));
                    self.inlines(content);
                    let _ = writeln!(self.out, "</h{level}>");
                }
                BlockKind::Quote(c) => {
                    self.out.push_str("<blockquote>");
                    self.blocks(c);
                    self.out.push_str("</blockquote>\n");
                }
                BlockKind::List { kind, items } => {
                    if let ListKind::Ordered { start } = kind {
                        let _ = write!(self.out, "<ol start=\"{start}\">");
                    } else {
                        self.out.push_str("<ul>");
                    }
                    for item in items {
                        self.out.push_str("<li>");
                        match item.task() {
                            TaskState::Checked => self.out.push_str(
                                "<input type=\"checkbox\" disabled checked aria-label=\"Task\">",
                            ),
                            TaskState::Unchecked => self
                                .out
                                .push_str("<input type=\"checkbox\" disabled aria-label=\"Task\">"),
                            TaskState::Plain => {}
                        }
                        self.blocks(item.blocks());
                        self.out.push_str("</li>");
                    }
                    self.out
                        .push_str(if matches!(kind, ListKind::Ordered { .. }) {
                            "</ol>\n"
                        } else {
                            "</ul>\n"
                        });
                }
                BlockKind::Code { kind, text } => {
                    let info = kind.info().unwrap_or_default();
                    let language = info.split_whitespace().next().unwrap_or_default();
                    if language.eq_ignore_ascii_case("mermaid") {
                        let _ = writeln!(
                            self.out,
                            "<pre class=\"mermaid-source\" data-mermaid-diagram><code data-language=\"{}\">{}</code></pre>",
                            escape(info),
                            escape(text)
                        );
                    } else {
                        let _ = writeln!(
                            self.out,
                            "<pre><code data-language=\"{}\">{}</code></pre>",
                            escape(language),
                            escape(text)
                        );
                    }
                }
                BlockKind::Rule => self.out.push_str("<hr>\n"),
                BlockKind::Literal(text) => {
                    let _ = writeln!(self.out, "<pre class=\"literal\">{}</pre>", escape(text));
                }
                BlockKind::Table(table) => {
                    self.out
                        .push_str("<div class=\"table-scroll\"><table><thead>");
                    self.row(table.header().cells(), table.alignments(), true);
                    self.out.push_str("</thead><tbody>");
                    for row in table.rows() {
                        self.row(row.cells(), table.alignments(), false);
                    }
                    self.out.push_str("</tbody></table></div>\n");
                }
            }
        }
    }
    fn row(&mut self, cells: &[TableCell], alignments: &[Alignment], head: bool) {
        self.out.push_str("<tr>");
        let tag = if head { "th" } else { "td" };
        for (i, cell) in cells.iter().enumerate() {
            let align = match alignments.get(i) {
                Some(Alignment::Center) => "center",
                Some(Alignment::Right) => "right",
                _ => "left",
            };
            let _ = write!(self.out, "<{tag} class=\"align-{align}\">");
            self.inlines(cell.inlines());
            let _ = write!(self.out, "</{tag}>");
        }
        self.out.push_str("</tr>");
    }
    fn inlines(&mut self, inlines: &[Inline]) {
        for inline in inlines {
            match inline.kind() {
                InlineKind::Text(s) => self.out.push_str(&escape(s)),
                InlineKind::Code(s) => {
                    let _ = write!(self.out, "<code>{}</code>", escape(s));
                }
                InlineKind::Emphasis(c) => self.wrapped("em", c),
                InlineKind::Strong(c) => self.wrapped("strong", c),
                InlineKind::Strikethrough(c) => self.wrapped("del", c),
                InlineKind::SoftBreak => self.out.push('\n'),
                InlineKind::HardBreak => self.out.push_str("<br>\n"),
                InlineKind::Link { id, content } => {
                    let link = self
                        .document
                        .link(*id)
                        .expect("parser link IDs always index their document");
                    let attributes = match resolve(self.path, link.destination().as_str()) {
                        Ok(Destination::External(url)) => Some(format!(
                            "href=\"{}\" target=\"_blank\" rel=\"noopener noreferrer\"",
                            escape(url.as_str())
                        )),
                        Ok(Destination::Local { path, anchor }) if path.is_markdown() => {
                            let fragment = anchor.as_ref().map_or(String::new(), |anchor| {
                                format!("#{}", encode(anchor.as_str()))
                            });
                            Some(format!(
                                "href=\"/?file={}{fragment}\" data-path=\"{}\" data-anchor=\"{}\"",
                                encode(path.as_str()),
                                escape(path.as_str()),
                                escape(anchor.as_ref().map_or("", Anchor::as_str))
                            ))
                        }
                        _ => None,
                    };
                    if let Some(attributes) = attributes {
                        let _ = write!(
                            self.out,
                            "<a {attributes} data-link-id=\"{id}\" title=\"{}\">",
                            escape(link.title().unwrap_or_default())
                        );
                        if content.is_empty() {
                            self.out.push_str("[link]");
                        } else {
                            self.inlines(content);
                        }
                        self.out.push_str("</a>");
                    } else {
                        self.out.push_str(
                            "<span class=\"blocked\" title=\"Unsupported or unsafe destination\">",
                        );
                        self.inlines(content);
                        self.out.push_str("</span>");
                    }
                }
                InlineKind::Image {
                    destination,
                    title,
                    alt,
                } => {
                    let alt = plain_text(alt);
                    if let Ok(Destination::Local { path, .. }) =
                        resolve(self.path, destination.as_str())
                        && ImageFormat::from_path(path.as_str()).is_some()
                    {
                        let _ = write!(
                            self.out,
                            "<img src=\"/image?path={}&amp;v={}\" alt=\"{}\" title=\"{}\" loading=\"lazy\">",
                            encode(path.as_str()),
                            self.revision,
                            escape(&alt),
                            escape(title.as_deref().unwrap_or_default())
                        );
                    } else {
                        let _ = write!(
                            self.out,
                            "<span class=\"image-placeholder\">[image: {}]</span>",
                            escape(&alt)
                        );
                    }
                }
            }
        }
    }
    fn wrapped(&mut self, tag: &str, content: &[Inline]) {
        let _ = write!(self.out, "<{tag}>");
        self.inlines(content);
        let _ = write!(self.out, "</{tag}>");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn path(value: &str) -> RootRelativePath {
        RootRelativePath::new(value).unwrap()
    }
    #[test]
    fn raw_html_schemes_attributes_and_remote_images_are_inert() {
        let doc = Document::parse("# 日本語\n\n<script>alert(1)</script>\n\n[x](javascript:alert) [y](data:text/html,evil) [z](https://example.com) ![remote](https://example.com/x.png) ![svg](x.svg) ![local](../img/a.png)\n\n[relative](../next.md#日本語)\n\n`<iframe>`").unwrap();
        let out = render(&doc, &path("docs/page.md"), Revision::new(42));
        assert!(!out.contains("<script>"));
        assert!(!out.contains("<iframe>"));
        assert!(out.contains("&lt;script&gt;"));
        assert!(!out.contains("href=\"javascript:"));
        assert!(!out.contains("href=\"data:"));
        assert!(!out.contains("src=\"https:"));
        assert!(!out.contains("src=\"x.svg"));
        assert!(out.contains("src=\"/image?path=img%2Fa%2Epng&amp;v=42"));
        assert!(out.contains("data-path=\"next.md\" data-anchor=\"日本語\""));
        assert!(out.contains("rel=\"noopener noreferrer\""));
        assert!(out.contains(&format!("id=\"{}\"", doc.headings()[0].id())));
        let layout =
            markdown_ratatui::Layout::new(&doc, 60, &markdown_ratatui::LayoutOptions::default())
                .unwrap();
        assert_eq!(layout.headings()[0].heading_id(), doc.headings()[0].id());
        for position in layout.links() {
            assert!(
                out.contains(&format!("data-link-id=\"{}\"", position.link_id()))
                    || out.contains("class=\"blocked\"")
            );
        }
    }

    #[test]
    fn mermaid_fences_are_marked_for_browser_rendering_and_remain_escaped() {
        let doc = Document::parse(
            "```MeRmAiD title=flow\nflowchart LR\n  A[<script>alert(1)</script>] --> B\n```",
        )
        .unwrap();
        let out = render(&doc, &path("README.md"), Revision::default());
        assert!(out.contains("<pre class=\"mermaid-source\" data-mermaid-diagram>"));
        assert!(out.contains("data-language=\"MeRmAiD title=flow\""));
        assert!(out.contains("A[&lt;script&gt;alert(1)&lt;/script&gt;] --&gt; B"));
        assert!(!out.contains("<script>"));
    }

    #[test]
    fn ordinary_code_fences_are_not_marked_as_mermaid() {
        let doc = Document::parse("```rust\nfn main() {}\n```").unwrap();
        let out = render(&doc, &path("README.md"), Revision::default());
        assert!(out.contains("<pre><code data-language=\"rust\">"));
        assert!(!out.contains("data-mermaid-diagram"));
    }
}
