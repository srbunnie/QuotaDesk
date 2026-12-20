pub fn short_commit(value: &str) -> Option<&str> {
    let value = value.trim();
    if (7..=64).contains(&value.len()) && value.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Some(&value[..7]);
    }
    None
}

pub fn channel(value: &str) -> Option<&str> {
    let value = value.trim();
    if !value.is_empty()
        && value.len() <= 32
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    {
        return Some(value);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_metadata_requires_a_hex_commit_and_a_short_channel_label() {
        assert_eq!(
            short_commit(" 9a864c2d372451725385656bad2133fbcac30d50 "),
            Some("9a864c2")
        );
        assert_eq!(short_commit(""), None);
        assert_eq!(short_commit("release"), None);
        assert_eq!(short_commit("9a864c2\nrelease"), None);
        assert_eq!(channel(" beta "), Some("beta"));
        assert_eq!(channel(""), None);
        assert_eq!(channel("beta\ncargo:rerun-if-env-changed=OTHER"), None);
    }
}
