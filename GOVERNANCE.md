# Governance

Rebecca is a community-driven open-source project.

## Roles

- **Contributors**: Anyone who submits issues, RFCs, documentation, examples, or PRs.
- **Maintainers**: Trusted contributors with merge rights who steward the codebase quality, review RFCs, and cut releases.
- **BDFL (Benevolent Dictator For Lamentation)**: The repository creator (`@JRH89`), who holds tie-breaking authority on language direction and maintainer appointments.

## Decision Process

1. **Small fixes, tests, docs, and examples**: Standard PR review; 1 maintainer approval to merge.
2. **New language anti-features, syntax changes, or new dependencies**: Require an RFC in `docs/rfcs/`.
   - Open a PR with the RFC document.
   - Allow at least 72 hours for community feedback (unless fast-tracked by unanimous maintainer consent).
   - Once accepted, the RFC is merged and implementation PRs may reference it.

## Versioning

Rebecca follows Semantic Versioning (`MAJOR.MINOR.PATCH`), except we reserve the right to make breaking changes to error messages at any time if we think of a funnier one.
