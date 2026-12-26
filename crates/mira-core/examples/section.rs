//! Run with `cargo run -p mira-core --example section -- . README.md try-it`.
use mira_core::{DocumentSnapshot, Repository, RootRelativePath, model::SourceSpan};
use std::{env, error::Error, io::Write};

fn section<'a>(snapshot: &'a DocumentSnapshot, id: &str) -> Option<&'a str> {
    let mut headings = snapshot.document().headings().iter();
    let selected = headings.find(|heading| heading.id().as_str() == id)?;
    let span: SourceSpan = selected.span();
    let source = snapshot.source();
    let end = headings
        .find(|next| next.level() <= selected.level())
        .map_or(source.len(), |next| next.span().start());
    source.get(span.start()..end)
}

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = env::args_os().skip(1);
    let root = args.next().ok_or("expected a root directory")?;
    let path = args.next().ok_or("expected a relative path")?;
    let id = args.next().ok_or("expected a heading ID")?;
    let mut repo = Repository::open(root, false)?;
    let path = RootRelativePath::new(path.to_str().ok_or("invalid UTF-8 path")?)?;
    let snapshot = repo.document_snapshot(&path)?;
    let excerpt =
        section(&snapshot, id.to_str().ok_or("invalid UTF-8 ID")?).ok_or("heading not found")?;
    std::io::stdout().write_all(excerpt.as_bytes())?;
    Ok(())
}

#[test]
fn sections_preserve_source_boundaries() {
    let root = tempfile::tempdir().unwrap();
    let first = "## 同名\r\n本文🦀\r\n### 子\r\n```md\r\n# 見出しではない\r\n```\r\n";
    let second = "## 同名\r\n別の段落\r\n";
    let last = "# 末尾\r\n改行なし";
    let source = format!("# 親\r\n{first}{second}{last}");
    std::fs::write(root.path().join("例.md"), source).unwrap();
    let mut repo = Repository::open(root.path(), false).unwrap();
    let snapshot = repo.document_snapshot(&repo.snapshot().files[0]).unwrap();
    assert_eq!(section(&snapshot, "同名"), Some(first));
    assert_eq!(section(&snapshot, "同名-1"), Some(second));
    assert_eq!(section(&snapshot, "末尾"), Some(last));
    assert_eq!(section(&snapshot, "見出しではない"), None);
}
