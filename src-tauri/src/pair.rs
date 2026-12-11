//! Which server pair a build talks to. Shared with `build.rs` (a `#[path]` module), which refuses
//! to build a mixed pair, and with the app (`capabilities.pair`).
#![allow(dead_code)]

/// The two server pairs a build may point at. An API and a Notebook always travel together: a
/// session minted by one pair is meaningless to the other, and a hand-off code from the test API
/// opened on the real Notebook (or the reverse) would sign nobody in. Never mix them.
struct Pair {
    name: &'static str,
    api: &'static str,
    web: &'static str,
}

const PAIRS: &[Pair] = &[
    Pair {
        name: "test",
        api: "https://tn-api-test.bapbean.com",
        web: "https://tn-test.bapbean.com",
    },
    // Defined, not built by default. The service sits behind one host with an exact-match router
    // (ADR-08 PO-Q2), so the base is the bare host.
    Pair {
        name: "release",
        api: "https://id.thing.ai.vn",
        web: "https://notebook.thing.ai.vn",
    },
];

fn host(url: &str) -> Option<&str> {
    let rest = url.split_once("://")?.1;
    rest.split(['/', ':', '?', '#'])
        .next()
        .filter(|h| !h.is_empty())
}

fn is_local(url: &str) -> bool {
    matches!(host(url), Some("localhost" | "127.0.0.1" | "[::1]"))
}

/// Api base, Notebook base and the pair's name.
pub type Resolved = (Option<String>, Option<String>, Option<&'static str>);

/// `THINGEDU_PROFILE=test|release` fills both addresses; explicit `THINGEDU_API_BASE` /
/// `THINGEDU_WEB_BASE` override them. Returns the pair name for `capabilities.pair`, or `None`
/// when no address is set (a guest-only build). Panics on a mixed or unknown pair.
pub fn resolve_pair(
    profile: Option<&str>,
    api: Option<&str>,
    web: Option<&str>,
) -> Result<Resolved, String> {
    let named = match profile.map(str::trim).filter(|p| !p.is_empty()) {
        None => None,
        Some(p) => Some(
            PAIRS
                .iter()
                .find(|pair| pair.name == p)
                .ok_or_else(|| format!("THINGEDU_PROFILE={p}: expected test or release"))?,
        ),
    };
    let api = api
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(str::to_string)
        .or(named.map(|p| p.api.to_string()));
    let web = web
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(str::to_string)
        .or(named.map(|p| p.web.to_string()));
    let (Some(a), Some(w)) = (&api, &web) else {
        return match (&api, &web) {
            (None, None) => Ok((None, None, None)),
            _ => Err("THINGEDU_API_BASE and THINGEDU_WEB_BASE must be set together".into()),
        };
    };
    if is_local(a) && is_local(w) {
        return Ok((api, web, Some("local")));
    }
    for pair in PAIRS {
        if host(a) == host(pair.api) && host(w) == host(pair.web) {
            if !a.starts_with("https://") || !w.starts_with("https://") {
                return Err("a non-local build accepts https addresses only".into());
            }
            return Ok((api, web, Some(pair.name)));
        }
    }
    Err(format!(
        "THINGEDU_API_BASE ({a}) and THINGEDU_WEB_BASE ({w}) are not one pair: use \
         tn-api-test.bapbean.com with tn-test.bapbean.com, or id.thing.ai.vn with notebook.thing.ai.vn"
    ))
}

/// The profile written into a staged device service's `MANIFEST.sha256` (`# profile: test`).
pub fn staged_profile(manifest: &str) -> Option<&str> {
    manifest
        .lines()
        .find_map(|l| l.strip_prefix("# profile:"))
        .map(str::trim)
}

/// A staged package must belong to the pair the build points at: never the TEST package in a
/// release build, nor the release package in a test build. `local` builds take either.
pub fn check_staged(pair: Option<&str>, manifest: &str) -> Result<(), String> {
    let staged = staged_profile(manifest).ok_or("the staged device service has no profile line")?;
    match pair {
        Some(pair @ ("test" | "release")) if pair != staged => Err(format!(
            "the staged device service is the {staged} package but this build is the {pair} pair"
        )),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pair(
        profile: Option<&str>,
        api: Option<&str>,
        web: Option<&str>,
    ) -> Result<Option<&'static str>, String> {
        resolve_pair(profile, api, web).map(|(_, _, p)| p)
    }

    #[test]
    fn a_named_profile_fills_in_both_addresses() {
        let (api, web, p) = resolve_pair(Some("test"), None, None).unwrap();
        assert_eq!(api.as_deref(), Some("https://tn-api-test.bapbean.com"));
        assert_eq!(web.as_deref(), Some("https://tn-test.bapbean.com"));
        assert_eq!(p, Some("test"));
        let (api, web, p) = resolve_pair(Some("release"), None, None).unwrap();
        assert_eq!(api.as_deref(), Some("https://id.thing.ai.vn"));
        assert_eq!(web.as_deref(), Some("https://notebook.thing.ai.vn"));
        assert_eq!(p, Some("release"));
    }

    #[test]
    fn explicit_addresses_of_one_pair_are_accepted() {
        assert_eq!(
            pair(
                None,
                Some("https://tn-api-test.bapbean.com"),
                Some("https://tn-test.bapbean.com")
            ),
            Ok(Some("test"))
        );
        assert_eq!(
            pair(
                None,
                Some("https://id.thing.ai.vn/"),
                Some("https://notebook.thing.ai.vn")
            ),
            Ok(Some("release"))
        );
    }

    #[test]
    fn mixing_the_test_api_with_the_real_notebook_or_the_reverse_fails_the_build() {
        assert!(pair(
            None,
            Some("https://tn-api-test.bapbean.com"),
            Some("https://notebook.thing.ai.vn")
        )
        .is_err());
        assert!(pair(
            None,
            Some("https://id.thing.ai.vn"),
            Some("https://tn-test.bapbean.com")
        )
        .is_err());
        assert!(pair(Some("test"), None, Some("https://notebook.thing.ai.vn")).is_err());
        assert!(pair(
            None,
            Some("https://api.example.com"),
            Some("https://web.example.com")
        )
        .is_err());
    }

    #[test]
    fn one_address_alone_and_an_unknown_profile_fail() {
        assert!(pair(None, Some("https://tn-api-test.bapbean.com"), None).is_err());
        assert!(pair(None, None, Some("https://tn-test.bapbean.com")).is_err());
        assert!(pair(Some("staging"), None, None).is_err());
    }

    #[test]
    fn a_staged_package_must_match_the_pair() {
        let test = "# profile: test\n# source-commit: x\n";
        let release = "# profile: release\n";
        assert_eq!(check_staged(Some("test"), test), Ok(()));
        assert_eq!(check_staged(Some("release"), release), Ok(()));
        assert!(check_staged(Some("release"), test).is_err());
        assert!(check_staged(Some("test"), release).is_err());
        assert_eq!(check_staged(Some("local"), test), Ok(()));
        assert_eq!(check_staged(None, release), Ok(()));
        assert!(check_staged(Some("test"), "no profile here").is_err());
    }

    #[test]
    fn nothing_set_is_a_guest_only_build() {
        assert_eq!(pair(None, None, None), Ok(None));
        assert_eq!(pair(Some(" "), Some(""), None), Ok(None));
    }

    #[test]
    fn a_real_pair_needs_https_and_this_computer_is_local() {
        assert!(pair(
            None,
            Some("http://tn-api-test.bapbean.com"),
            Some("https://tn-test.bapbean.com")
        )
        .is_err());
        assert_eq!(
            pair(
                None,
                Some("http://localhost:8141"),
                Some("http://127.0.0.1:3000")
            ),
            Ok(Some("local"))
        );
        assert!(pair(
            None,
            Some("http://localhost:8141"),
            Some("https://tn-test.bapbean.com")
        )
        .is_err());
    }
}
