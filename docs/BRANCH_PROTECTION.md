# Main Branch Protection Policy

`AbuShyedHemel/kairo` protects `main` to enforce clean open-source review and CI verification:

- **Direct pushes to `main` are blocked** (`enforce_admins: true`).
- **Pull Request required before merging** (`required_pull_request_reviews`).
- **Required CI checks must pass**:
  - `test-and-lint` (`cargo fmt`, `cargo clippy`, `cargo test`)
  - `package-deb` (`.deb` + tarball build verification)
- **Force pushes and branch deletions are disabled**.
- **Conversation resolution required** before merge.

Maintainers can inspect or re-apply protection via:

```bash
gh api repos/AbuShyedHemel/kairo/branches/main/protection
```
