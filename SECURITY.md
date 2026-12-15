# Security Policy & Safety Invariants

DevClean treats disk cleanup as a high-risk filesystem operation. The following invariants are enforced in `crates/core` and covered by unit tests:

1. **No Permanent Delete by Policy**: `DEVCLEAN_ALLOW_PERMANENT_DELETE=true` is rejected at config validation time. Every clean moves targets into a verifiable quarantine or the OS Recycle Bin.
2. **Manifest-First Execution**: A batch manifest and its SHA-256 digest are persisted before the first file move. If writing the manifest fails, nothing is touched.
3. **Hard-Protected L3 Data**: `rules::is_protected_component` and protected L3 rules block deletion of user configs, credentials, `.git`, `.env`, AI session databases, and `.devclean-quarantine` regardless of ruleset updates.
4. **Signed Ruleset Updates**: Incoming remote rulesets must pass Ed25519 signature verification (`update::verify_package`). Protected L3 rules cannot be removed or weakened, and any level escalation requires explicit user confirmation.
5. **Strict Quarantine Boundaries**: Both `restore_batch` and `purge_batch` verify that every quarantined path in a manifest lives strictly inside an authorized batch quarantine root (default or per-volume `.devclean-quarantine/<batch_id>`), preventing path traversal or tampered-manifest deletion.
6. **Read-Only Project Discovery & No Privilege Escalation**: Project scanning never offers direct project deletion, never follows symlinks/reparse points, and reveals folders without invoking a command shell.

## Reporting a Vulnerability

If you discover a bypass of any safety invariant above (e.g., L3 bypass, manifest tampering, symlink traversal, or command injection), please report it privately before public disclosure.
