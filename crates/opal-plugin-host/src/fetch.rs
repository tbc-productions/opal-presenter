//! A plugin's HTTPS requests: only to the hosts its manifest lists.

use std::time::Duration;

use crate::runner::opal::plugin::host::{Request, Response};

/// How long a request may take.
const TIMEOUT: Duration = Duration::from_secs(30);
/// The most a response may hold.
const LIMIT: u64 = 16 * 1024 * 1024;

/// The host part of `url`, if it is an `https://` address.
fn https_host(url: &str) -> Option<String> {
    let rest = url.strip_prefix("https://")?;
    let authority = rest.split(['/', '?', '#']).next()?;
    // No user information, which could hide the real host.
    if authority.contains('@') {
        return None;
    }
    let host = authority.split(':').next()?.to_ascii_lowercase();
    (!host.is_empty()).then_some(host)
}

/// Whether a plugin allowed `allowed` hosts may reach `url`.
pub(crate) fn allowed(allowed: &[String], url: &str) -> Result<(), String> {
    let host = https_host(url).ok_or_else(|| format!("`{url}` isn't an https:// address"))?;
    if allowed
        .iter()
        .any(|listed| listed.eq_ignore_ascii_case(&host))
    {
        Ok(())
    } else {
        Err(format!(
            "the plugin may not reach {host}: it isn't listed under permissions.network"
        ))
    }
}

/// Sends `request`, if its host is one of `network`. Redirects aren't
/// followed: a plugin sees them as they are.
pub(crate) fn fetch(network: &[String], request: Request) -> Result<Response, String> {
    allowed(network, &request.url)?;
    let tls = ureq::tls::TlsConfig::builder()
        .root_certs(ureq::tls::RootCerts::PlatformVerifier)
        .build();
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .tls_config(tls)
        .https_only(true)
        .max_redirects(0)
        .http_status_as_error(false)
        .timeout_global(Some(TIMEOUT))
        .build()
        .into();
    let mut builder = ureq::http::Request::builder()
        .method(request.method.to_ascii_uppercase().as_str())
        .uri(&request.url);
    for (name, value) in &request.headers {
        builder = builder.header(name, value);
    }
    let http = builder
        .body(request.body)
        .map_err(|error| format!("the request can't be made: {error}"))?;
    let mut response = agent.run(http).map_err(|error| error.to_string())?;
    let status = response.status().as_u16();
    let headers = response
        .headers()
        .iter()
        .filter_map(|(name, value)| Some((name.to_string(), value.to_str().ok()?.to_owned())))
        .collect();
    let body = response
        .body_mut()
        .with_config()
        .limit(LIMIT)
        .read_to_vec()
        .map_err(|error| error.to_string())?;
    Ok(Response {
        status,
        headers,
        body,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_listed_https_hosts_are_reached() {
        let network = vec!["api.example.org".to_owned()];
        assert!(allowed(&network, "https://api.example.org/v1?x=1").is_ok());
        assert!(allowed(&network, "https://API.example.org:443/").is_ok());
        for url in [
            "http://api.example.org/",
            "https://example.org/",
            "https://api.example.org.evil.com/",
            "https://api.example.org@evil.com/",
            "ftp://api.example.org/",
        ] {
            assert!(allowed(&network, url).is_err(), "{url}");
        }
    }
}
