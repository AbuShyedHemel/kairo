## Summary

<!-- Describe what this PR changes and why. -->

## Related Issue

Closes #

## Checklist

- [ ] `cargo fmt --all -- --check` passes
- [ ] `cargo clippy --workspace --all-targets -- -D warnings` passes
- [ ] `cargo test --workspace` passes
- [ ] Disabled features still allocate zero background pollers/listeners
- [ ] No telemetry or hidden network calls added
