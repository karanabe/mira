# Security policy

## Supported versions

The latest release and the `main` branch receive security fixes. Older release
lines are not maintained. Before the first tagged release, `main` is the only
supported version.

## Report a vulnerability privately

Use **Report a vulnerability** in this repository's Security tab when it is
available. If private vulnerability reporting is not enabled, contact the
maintainer through the [karanabe GitHub profile](https://github.com/karanabe)
to arrange a private channel. Do not include exploit details, sensitive sample
documents or undisclosed paths in a public issue.

Include the affected version or commit, platform, command-line options, impact,
minimal reproduction steps and any proposed mitigation. You may redact local
paths and document content. The maintainer will confirm receipt, investigate
the report and coordinate disclosure and a fix according to its severity.

## Security boundary

Mira treats Markdown and repository filenames as untrusted, but it trusts the
person who starts the process and chooses `--root` and the bind address. Web
mode is read-only and has no authentication or TLS. Binding an explicit
non-loopback address makes the permitted Markdown and raster images available
to anyone who can reach that socket; use a trusted network or an authenticated
reverse proxy. The full boundary and resource limits are documented in the
[README](README.md#local-security-boundary).
