# Vendored Mermaid

Web mode embeds `mermaid.min.js` from the official
[`mermaid` 11.17.2 npm package](https://www.npmjs.com/package/mermaid/v/11.17.2).
The runtime never downloads Mermaid and does not require Node. `LICENSE` is the
unchanged license file from that package.

Package integrity:

```text
sha512-V6K3C8EBdEsPFZXSKMJe6ppQOENxuHARr9GvHX4hh47lAbhMRD9qf4oEK7LoaRQxULMa80/qt5gHO73aCleBBg==
```

Vendored JavaScript SHA-256:

```text
581ed7d74bd9048d0e3a91363927d72ef22942d7722546b27f7cc29e35390eb8
```

When updating, copy `dist/mermaid.min.js` and `LICENSE` without modification,
record the new package integrity and JavaScript hash here, review Mermaid's
security notes and changelog, then rerun the Rust and browser suites. Audit the
production dependency tree resolved from the pinned package version with
`npm audit --omit=dev`.
