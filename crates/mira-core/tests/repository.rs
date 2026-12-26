use mira_core::{
    Destination, FileError, ImageFormat, MAX_SEARCH_HITS, Repository, RootRelativePath,
    model::ParseError, resolve,
};
use std::{fs, sync::Arc};

fn path(name: &str) -> RootRelativePath {
    RootRelativePath::new(name).unwrap()
}

#[test]
fn read_navigate_search_and_load_a_local_image() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("日本語 notes");
    fs::create_dir_all(root.join("sub dir")).unwrap();
    let source = "# 同名\r\n# 同名\r\n[ここ](#同名-1) [別](../別%20文書.md#章)\r\n";
    fs::write(root.join("sub dir/日本語.md"), source).unwrap();
    fs::write(root.join("別 文書.md"), "# 章").unwrap();
    let png = b"\x89PNG\r\n\x1a\n";
    fs::write(root.join("画像.png"), png).unwrap();

    let mut repo = Repository::open(root, false).unwrap();
    let index = repo.snapshot();
    let current = path("sub dir/日本語.md");
    assert_eq!(index.files, [current.clone(), path("別 文書.md")]);
    assert_eq!(index.images, [path("画像.png")]);
    assert_eq!(index.revision, repo.update().revision);
    let read = repo.document_snapshot(&current).unwrap();
    assert_eq!(read.source(), source);
    assert_eq!(read.path(), &current);
    let doc = read.document();
    let heading = &doc.headings()[1];
    assert_eq!(
        heading.span().get(read.source()).unwrap().trim_end(),
        "# 同名"
    );
    for (link, (file, id)) in doc
        .links()
        .iter()
        .zip([(&current, "同名-1"), (&path("別 文書.md"), "章")])
    {
        let Destination::Local {
            path,
            anchor: Some(anchor),
        } = resolve(&current, link.destination().as_str()).unwrap()
        else {
            panic!()
        };
        assert_eq!(&path, file);
        assert_eq!(anchor.as_str(), id);
        assert!(
            repo.document(&path)
                .unwrap()
                .headings()
                .iter()
                .any(|h| h.id().as_str() == id)
        );
    }
    assert_eq!(doc.links().len(), 2);
    let Destination::Local { path: image, .. } = resolve(&current, "../画像.png").unwrap() else {
        panic!()
    };
    assert_eq!(
        repo.image(&image).unwrap(),
        (png.to_vec(), ImageFormat::Png)
    );

    // Raw syntax crosses a CRLF and would wrap differently at different widths.
    let hits = repo.search("同名\r\n[ここ]", 1, || false);
    assert!(!hits.truncated);
    let hit = &hits.hits[0];
    assert_eq!(hit.line, 2);
    assert_eq!(hit.range.start, "# 同名\r\n# ".len());
    assert_eq!(hit.get(&read), Some("同名\r\n[ここ]"));
    assert_eq!(hit.content_id, read.content_id());
    assert_eq!(hit.preview, source);
}

#[test]
fn edits_before_refresh_never_mix_source_models_or_hits() {
    let root = tempfile::tempdir().unwrap();
    let file = root.path().join("note.md");
    fs::write(&file, "# before").unwrap();
    let mut repo = Repository::open(root.path(), false).unwrap();
    let original = repo.snapshot();
    let name = &original.files[0];
    let before = repo.document_snapshot(name).unwrap();
    assert!(Arc::ptr_eq(&before, &repo.document_snapshot(name).unwrap()));
    let hit = repo.search("before", 1, || false).hits.pop().unwrap();
    fs::write(&file, "# edited").unwrap();
    let after = repo.document_snapshot(name).unwrap();
    assert_eq!(original.revision, repo.snapshot().revision);
    assert_ne!(before.content_id(), after.content_id());
    assert_eq!(hit.get(&before), Some("before"));
    assert_eq!(hit.get(&after), None);
    for (snapshot, title) in [(&before, "before"), (&after, "edited")] {
        let heading = &snapshot.document().headings()[0];
        assert_eq!(heading.text(), title);
        assert_eq!(
            heading.span().get(snapshot.source()),
            Some(snapshot.source())
        );
        assert_eq!(snapshot.source(), format!("# {title}"));
    }
    assert!(repo.refresh().unwrap());
    assert!(repo.snapshot().revision > original.revision);
    assert_eq!(
        repo.document_snapshot(name).unwrap().content_id(),
        after.content_id()
    );
    fs::write(root.path().join("save.tmp"), "# latest").unwrap();
    fs::rename(root.path().join("save.tmp"), &file).unwrap();
    assert!(repo.refresh().unwrap());
    assert_eq!(repo.document_snapshot(name).unwrap().source(), "# latest");
    fs::rename(file, root.path().join("moved.md")).unwrap();
    assert!(repo.refresh().unwrap());
    assert!(repo.document_snapshot(name).is_err());
    assert!(repo.update().changed.contains(name));
    assert!(repo.update().changed.contains(&path("moved.md")));
    fs::remove_file(root.path().join("moved.md")).unwrap();
    assert!(repo.refresh().unwrap());
    assert!(repo.document_snapshot(&path("moved.md")).is_err());
    assert_eq!(hit.get(&before), Some("before"));
}

#[test]
fn literal_search_is_bounded_cancellable_and_reports_skips() {
    let root = tempfile::tempdir().unwrap();
    fs::write(root.path().join("a.md"), [0xff]).unwrap();
    fs::write(
        root.path().join("b.md"),
        format!("{}\n\nX", "界".repeat(500)),
    )
    .unwrap();
    fs::write(root.path().join("c.md"), "X".repeat(MAX_SEARCH_HITS)).unwrap();
    let mut repo = Repository::open(root.path(), false).unwrap();
    let result = repo.search("X", usize::MAX, || false);
    assert!(result.truncated);
    assert_eq!(result.hits.len(), MAX_SEARCH_HITS);
    assert_eq!(result.skipped, [path("a.md")]);
    assert_eq!(result.hits[0].path, path("b.md"));
    assert_eq!(result.hits[0].line, 3);
    assert_eq!(result.hits[0].range, 1502..1503);
    assert!(result.hits[0].preview.ends_with('X'));
    assert!(result.hits[0].preview.len() <= 240);
    assert_eq!(result.hits[1].path, path("c.md"));
    assert!(repo.search("X", 0, || false).truncated);
    assert!(repo.search("X", 1, || false).truncated);
    assert!(repo.search("x", 1, || false).hits.is_empty());
    assert!(repo.search("", 1, || false).hits.is_empty());
    let mut checks = 0;
    let partial = repo.search("界", 100, || {
        checks += 1;
        checks > 4
    });
    assert!(partial.cancelled);
    assert_eq!(partial.hits.len(), 2);
    assert!(!partial.truncated);
}

#[test]
fn ignored_paths_cannot_be_read_by_name_or_search() {
    let root = tempfile::tempdir().unwrap();
    fs::write(root.path().join(".gitignore"), "private.md\n").unwrap();
    fs::write(root.path().join(".ignore"), "secret.png\n").unwrap();
    fs::write(root.path().join("private.md"), "private").unwrap();
    fs::write(root.path().join("secret.png"), b"\x89PNG\r\n\x1a\n").unwrap();
    fs::create_dir(root.path().join("target")).unwrap();
    fs::write(root.path().join("target/private.md"), "private").unwrap();
    let mut repo = Repository::open(root.path(), false).unwrap();
    assert!(repo.document_snapshot(&path("private.md")).is_err());
    assert!(repo.image(&path("secret.png")).is_err());
    assert!(repo.search("private", 10, || false).hits.is_empty());
    let mut all = Repository::open(root.path(), true).unwrap();
    assert_eq!(all.search("private", 10, || false).hits.len(), 1);
    assert!(all.image(&path("secret.png")).is_ok());
    assert!(all.document(&path("target/private.md")).is_err());
    fs::remove_file(root.path().join(".gitignore")).unwrap();
    assert!(repo.refresh().unwrap());
    assert!(repo.document(&path("private.md")).is_ok());
    for target in [
        "%FF.md",
        "a.md#%ff",
        "%2e%2e/out.md",
        "C:/out.md",
        "%5C%5Cserver/share.md",
    ] {
        assert!(resolve(&path("private.md"), target).is_err(), "{target}");
    }
}

#[test]
fn size_encoding_parse_and_format_limits_apply_to_public_reads() {
    let root = tempfile::tempdir().unwrap();
    for (name, limit) in [("huge.md", 2 << 20), ("huge.png", 16 << 20)] {
        fs::File::create(root.path().join(name))
            .unwrap()
            .set_len(limit + 1)
            .unwrap();
    }
    fs::write(root.path().join("fake.png"), b"GIF89a").unwrap();
    fs::write(root.path().join("bad.md"), [0xff]).unwrap();
    fs::write(root.path().join("deep.md"), format!("{}x", "> ".repeat(70))).unwrap();
    fs::write(root.path().join("complex.md"), "x\n\n".repeat(67_000)).unwrap();
    let mut repo = Repository::open(root.path(), false).unwrap();
    assert!(matches!(
        repo.document(&path("huge.md")),
        Err(FileError::TooLarge { .. })
    ));
    assert!(matches!(
        repo.image(&path("huge.png")),
        Err(FileError::TooLarge { .. })
    ));
    assert!(matches!(
        repo.image(&path("fake.png")),
        Err(FileError::InvalidImage)
    ));
    assert!(matches!(
        repo.document(&path("bad.md")),
        Err(FileError::Utf8(_))
    ));
    assert!(matches!(
        repo.document(&path("deep.md")),
        Err(FileError::Parse(ParseError::TooDeep { .. }))
    ));
    assert!(matches!(
        repo.document(&path("complex.md")),
        Err(FileError::Parse(ParseError::TooComplex { .. }))
    ));
    assert_eq!(repo.search("x", 10, || false).skipped.len(), 4);
}

#[test]
fn image_reads_recheck_signatures_after_replacement() {
    let root = tempfile::tempdir().unwrap();
    let cases: [(&str, &[u8], ImageFormat); 6] = [
        ("x.PNG", b"\x89PNG\r\n\x1a\n", ImageFormat::Png),
        ("x.jpg", b"\xff\xd8\xff", ImageFormat::Jpeg),
        ("x.jpeg", b"\xff\xd8\xff", ImageFormat::Jpeg),
        ("x.gif", b"GIF87a", ImageFormat::Gif),
        ("x.webp", b"RIFF....WEBP", ImageFormat::Webp),
        ("x.avif", b"....ftypavif", ImageFormat::Avif),
    ];
    for (name, bytes, _) in cases {
        fs::write(root.path().join(name), bytes).unwrap();
    }
    let repo = Repository::open(root.path(), false).unwrap();
    for (name, bytes, format) in cases {
        assert_eq!(repo.image(&path(name)).unwrap(), (bytes.to_vec(), format));
        fs::write(root.path().join(name), "<svg/>").unwrap();
        assert!(matches!(
            repo.image(&path(name)),
            Err(FileError::InvalidImage)
        ));
    }
}

#[test]
fn discovery_limits_documents_and_images_together() {
    let root = tempfile::tempdir().unwrap();
    for n in 0..10_000 {
        fs::File::create(root.path().join(format!("{n}.md"))).unwrap();
    }
    fs::File::create(root.path().join("one.png")).unwrap();
    assert!(matches!(
        Repository::open(root.path(), false),
        Err(FileError::TooManyFiles)
    ));
}

#[cfg(any(unix, windows))]
#[test]
fn replacing_a_cached_directory_with_a_link_cannot_escape_the_root() {
    let parent = tempfile::tempdir().unwrap();
    let root = parent.path().join("root");
    let nested = root.join("nested");
    let outside = parent.path().join("outside");
    fs::create_dir_all(&nested).unwrap();
    fs::create_dir(&outside).unwrap();
    for (dir, text) in [(&nested, "inside"), (&outside, "secret")] {
        fs::write(dir.join("a.md"), text).unwrap();
        fs::write(dir.join("a.gif"), b"GIF89a").unwrap();
    }
    let mut repo = Repository::open(&root, true).unwrap();
    let name = path("nested/a.md");
    assert_eq!(repo.document_snapshot(&name).unwrap().source(), "inside");
    fs::remove_dir_all(&nested).unwrap();

    #[cfg(unix)]
    std::os::unix::fs::symlink(&outside, &nested).unwrap();
    #[cfg(windows)]
    {
        // Junctions work without the symlink privilege. Pass only fixed names to cmd.
        let status = std::process::Command::new("cmd.exe")
            .current_dir(parent.path())
            .args(["/D", "/C", "mklink", "/J", r"root\nested", "outside"])
            .status()
            .unwrap();
        assert!(status.success());
    }
    assert!(repo.document_snapshot(&name).is_err());
    assert!(repo.image(&path("nested/a.gif")).is_err());
    assert!(repo.search("secret", 10, || false).hits.is_empty());
    assert!(repo.refresh().unwrap());
    assert!(repo.snapshot().files.is_empty());
    assert!(repo.snapshot().images.is_empty());
}
