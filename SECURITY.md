# Security policy

## Scope

ttyd-rs is an independent, experimental Rust reimplementation of a documented
subset of `tsl0922/ttyd`. It is not the official upstream project and is not
affiliated with or endorsed by the upstream maintainers.

The supported development line is `0.2.x` on `main`. The project does not yet
publish a production binary release. The enforced security boundaries and
known gaps are documented in [`docs/compatibility.md`](docs/compatibility.md).

## Reporting a vulnerability

Do not open a public issue for a suspected vulnerability or include exploit
details in a pull request. Report it privately through GitHub Security
Advisories:

<https://github.com/WODE25500/ttyd-rs/security/advisories/new>

Please include the affected commit or version, operating system, relevant
configuration, impact, and a minimal reproduction. Redact credentials,
authentication headers, terminal contents, TLS private keys, and production
signing material. Never attach a private key, passphrase, DPAPI escrow, or
unredacted terminal transcript.

The maintainer will review the report in the private advisory and coordinate
a fix and public disclosure. Do not disclose the issue publicly before a fix
or mitigation is available.

## Non-security issues

Use the public issue tracker for reproducible bugs, compatibility reports,
and documentation problems that do not contain sensitive details.

## Security-sensitive expectations

- Keep listener access on loopback unless authentication and TLS are configured.
- Configure `--trusted-proxy` only for direct proxy peers you control.
- Do not treat `Forwarded` or `X-Forwarded-Proto` headers as proof of TLS.
- Never place credentials, terminal output, private keys, or signing secrets in
  issues, pull requests, logs, or repository files.
