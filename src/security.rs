//! Shared security helpers: credential storage, token generation and safe
//! archive extraction. Kept in one place so the same rules apply to the MCP
//! HTTP endpoint, the config file and the self-updater.
use std::path::Path;

/// Length of a generated HTTP bearer token, in bytes (32 bytes -> 256 bits).
const TOKEN_BYTES: usize = 32;

/// Generate a URL-safe random token for the loopback MCP endpoint.
///
/// Uses `getrandom` (the OS CSPRNG) rather than timestamps or PIDs: the token
/// gates access to screenshot/OCR/AI tools and must be unguessable. Falls back
/// to a random-filled buffer only if the OS itself fails, which is treated as
/// a hard error by the caller.
pub fn random_token() -> std::io::Result<String> {
    let mut bytes = [0u8; TOKEN_BYTES];
    getrandom::fill(&mut bytes).map_err(|e| {
        // `getrandom::Error` is not `std::error::Error` on every target, so
        // convert via its Display to keep this portable across win/mac/linux.
        std::io::Error::other(e.to_string())
    })?;
    Ok(base64::Engine::encode(
        &base64::engine::general_purpose::URL_SAFE_NO_PAD,
        bytes,
    ))
}

/// Constant-time comparison of two ASCII secrets (bearer tokens). Length
/// differences still return immediately; equal-length inputs always take the
/// same path so a timing probe cannot reveal the token byte by byte.
pub fn secrets_equal(a: &str, b: &str) -> bool {
    let a = a.as_bytes();
    let b = b.as_bytes();
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

/// Whether a path component from an archive would escape `dest` when
/// extracted. Rejects `..`, absolute paths and Windows drive prefixes.
pub fn path_escapes_dest(name: &str, dest: &Path) -> bool {
    let p = Path::new(name);
    if p.is_absolute() {
        return true;
    }
    // Windows drive letters and UNC prefixes count as absolute there.
    let name = name.replace('\\', "/");
    if name.starts_with('/') || name.chars().nth(1) == Some(':') {
        return true;
    }
    // Reject any `..` component: `dest.join("../evil")` still starts with
    // `dest` as a *component* prefix, but extraction resolves it upwards.
    if p.components()
        .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return true;
    }
    !dest.join(p).starts_with(dest)
}

/// Restrict a freshly created file containing secrets to the owner only.
#[cfg(unix)]
pub fn restrict_owner_only(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
}

#[cfg(not(unix))]
pub fn restrict_owner_only(_path: &Path) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_is_url_safe_and_unique() {
        let a = random_token().unwrap();
        let b = random_token().unwrap();
        assert_ne!(a, b);
        assert!(a.len() >= 40);
        assert!(
            a.chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        );
    }

    #[test]
    fn secret_comparison_is_exact() {
        assert!(secrets_equal("abc", "abc"));
        assert!(!secrets_equal("abc", "abd"));
        assert!(!secrets_equal("abc", "abcd"));
        assert!(secrets_equal("", ""));
    }

    #[test]
    fn archive_path_guard() {
        let dest = Path::new("/tmp/unpack");
        assert!(path_escapes_dest("../evil", dest));
        assert!(path_escapes_dest("/etc/passwd", dest));
        assert!(path_escapes_dest("C:\\Windows\\x", dest));
        assert!(!path_escapes_dest("pinsight-1.0/bin/app.exe", dest));
        assert!(path_escapes_dest("a/b/../c", dest));
    }
}
