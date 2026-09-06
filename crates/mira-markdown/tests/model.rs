use mira_markdown::*;
const FIXTURE: &str = include_str!("../../../tests/fixtures/features.md");
#[test]
fn common_model_retains_semantics_and_source_metadata() {
    let doc = Document::parse(FIXTURE).unwrap();
    assert_eq!(
        doc.headings()
            .iter()
            .map(|h| h.id.as_str())
            .collect::<Vec<_>>(),
        ["mira-markdown-preview", "日本語", "日本語-1"]
    );
    let link = doc
        .links()
        .iter()
        .find(|l| l.destination == "guide.markdown#日本語")
        .unwrap();
    assert_eq!(link.text, "a local link");
    assert!(FIXTURE[link.range.clone()].contains("guide.markdown"));
    assert!(doc.blocks().iter().any(|b| matches!(&b.kind, BlockKind::Code { language, text } if language == "rust" && text.contains("println!"))));
    assert!(doc.blocks().iter().any(|b| matches!(&b.kind, BlockKind::Table { alignments, rows, .. } if alignments == &[Alignment::Left, Alignment::Center, Alignment::Right] && rows.len() == 2)));
    let list = doc
        .blocks()
        .iter()
        .find_map(|b| {
            if let BlockKind::List { start, items } = &b.kind {
                Some((start, items))
            } else {
                None
            }
        })
        .unwrap();
    assert_eq!(*list.0, Some(3));
    let nested = list.1[1]
        .blocks
        .iter()
        .find_map(|b| {
            if let BlockKind::List { items, .. } = &b.kind {
                Some(items)
            } else {
                None
            }
        })
        .unwrap();
    assert_eq!(
        nested.iter().map(|i| i.checked).collect::<Vec<_>>(),
        [Some(false), Some(true)]
    );
    assert!(
        doc.blocks()
            .iter()
            .any(|b| matches!(&b.kind, BlockKind::Literal(s) if s.contains("<script>")))
    );
    assert!(doc.blocks().iter().any(|b| matches!(&b.kind, BlockKind::Paragraph(c) if plain_text(c).contains("Incomplete **emphasis"))));
}
#[test]
fn unique_unicode_anchors_include_colliding_suffixes() {
    let doc = Document::parse("# X\n# X-1\n# X\n# !!!\n# 日本語\n# 日本語").unwrap();
    assert_eq!(
        doc.headings()
            .iter()
            .map(|h| h.id.as_str())
            .collect::<Vec<_>>(),
        ["x", "x-1", "x-2", "section", "日本語", "日本語-1"]
    );
}
#[test]
fn inline_structure_and_breaks_are_not_flattened() {
    let doc = Document::parse("a *b **c*** ~~d~~ `e`\nf  \ng ![**alt**](x.png)").unwrap();
    let BlockKind::Paragraph(c) = &doc.blocks()[0].kind else {
        panic!()
    };
    assert!(c.iter().any(|i| matches!(i.kind, InlineKind::Emphasis(_))));
    assert!(
        c.iter()
            .any(|i| matches!(i.kind, InlineKind::Strikethrough(_)))
    );
    assert!(c.iter().any(|i| matches!(i.kind, InlineKind::Code(_))));
    assert!(c.iter().any(|i| matches!(i.kind, InlineKind::SoftBreak)));
    assert!(c.iter().any(|i| matches!(i.kind, InlineKind::HardBreak)));
    assert!(
        c.iter()
            .any(|i| matches!(&i.kind, InlineKind::Image { alt, .. } if plain_text(alt) == "alt"))
    );
}
#[test]
fn resource_limits_fail_explicitly() {
    assert!(matches!(
        Document::parse_with_limits(
            "hello",
            Limits {
                max_bytes: 4,
                ..Limits::default()
            }
        ),
        Err(ParseError::TooLarge { .. })
    ));
    assert!(matches!(
        Document::parse_with_limits(
            "> > > > text",
            Limits {
                max_depth: 3,
                ..Limits::default()
            }
        ),
        Err(ParseError::TooDeep { .. })
    ));
    assert!(matches!(
        Document::parse_with_limits(
            "# hi",
            Limits {
                max_events: 1,
                ..Limits::default()
            }
        ),
        Err(ParseError::TooComplex { .. })
    ));
}
#[test]
fn hostile_destinations_and_terminal_controls_are_inert() {
    for url in [
        "javascript:alert(1)",
        "JaVaScRiPt:alert(1)",
        "data:text/html,a",
        "file:///etc/passwd",
        "//evil.test",
        "/etc/passwd",
        "http:\\evil",
        "\x1b]8;;http://evil",
        "java%73cript:alert(1)",
        "%68ttps://evil.test",
        "a%00.md",
    ] {
        assert_eq!(classify_target(url), TargetKind::Blocked, "{url}");
    }
    for url in [
        "https://example.com",
        "HTTP://example.com",
        "mailto:a@example.com",
    ] {
        assert_eq!(classify_target(url), TargetKind::External);
    }
    for url in ["#日本語", "../guide.md#top", "file%20name.md"] {
        assert_eq!(classify_target(url), TargetKind::Local);
    }
    let safe = terminal_text("hi\x1b[2J\x07\u{009b}\x7f\t日本語\nend");
    assert!(!safe.chars().any(|c| c.is_control() && c != '\n'));
    assert!(safe.contains("    日本語\nend"));
}
