//! Guarded range requests for upstream media URLs. Redirect validation follows
//! hongguo-open-player's web-media-guard.js.
//! SPDX-License-Identifier: GPL-3.0-only
use std::net::{IpAddr, Ipv6Addr};

use reqwest::{Client, Response, Url, header};

use crate::{Error, Result};

const MAX_REDIRECTS: usize = 5;

const TRUSTED_MEDIA_DOMAINS: [&str; 15] = [
    "hongguoduanju.com",
    "fqnovel.com",
    "fqnovelpic.com",
    "qznovelvod.com",
    "fqnovelvod.com",
    "douyinvod.com",
    "jspcdn.cn",
    "bytecdn.cn",
    "byteimg.com",
    "snssdk.com",
    "pstatp.com",
    "volces.com",
    "ibytedtos.com",
    "bytedance.com",
    "novelquickapp.com",
];

fn trusted_host(host: &str) -> bool {
    let host = host.to_ascii_lowercase();
    TRUSTED_MEDIA_DOMAINS
        .iter()
        .any(|domain| host == *domain || host.ends_with(&format!(".{domain}")))
}

fn loopback_or_unspecified(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(ip) => ip.is_loopback() || ip.is_unspecified(),
        IpAddr::V6(ip) => {
            ip.to_ipv4_mapped()
                .is_some_and(|ip| ip.is_loopback() || ip.is_unspecified())
                || ip.is_loopback()
                || ip.is_unspecified()
        }
    }
}

fn public_v4(ip: std::net::Ipv4Addr) -> bool {
    let octets = ip.octets();
    !(octets[0] == 0
        || octets[0] == 10
        || (octets[0] == 100 && (octets[1] & 0xc0) == 64)
        || octets[0] == 127
        || (octets[0] == 169 && octets[1] == 254)
        || (octets[0] == 172 && (octets[1] & 0xf0) == 16)
        || (octets[0] == 192 && octets[1] == 0 && octets[2] == 0)
        || (octets[0] == 192 && octets[1] == 0 && octets[2] == 2)
        || (octets[0] == 192 && octets[1] == 168)
        || (octets[0] == 198 && octets[1] == 51 && octets[2] == 100)
        || (octets[0] == 203 && octets[1] == 0 && octets[2] == 113)
        || octets[0] >= 224)
}

fn public_v6(ip: Ipv6Addr) -> bool {
    let segments = ip.segments();
    let global = (segments[0] & 0xe000) == 0x2000;
    let documentation = segments[0] == 0x2001 && segments[1] == 0x0db8;
    let teredo = segments[0] == 0x2001 && segments[1] == 0x0000;
    let six_to_four = segments[0] == 0x2002;
    global && !documentation && !teredo && !six_to_four
}

fn permitted_address(address: IpAddr, host: &str) -> bool {
    match address {
        IpAddr::V4(ip) => {
            let fake = ip.octets()[0] == 198 && (ip.octets()[1] & 0xfe) == 18;
            public_v4(ip) || fake || (!loopback_or_unspecified(address) && trusted_host(host))
        }
        IpAddr::V6(ip) => {
            public_v6(ip) || (!loopback_or_unspecified(address) && trusted_host(host))
        }
    }
}

fn public_hostname(host: &str) -> bool {
    if host.is_empty() || !host.contains('.') {
        return false;
    }
    !["localhost", "local", "internal", "lan", "home"]
        .iter()
        .any(|suffix| host == *suffix || host.ends_with(&format!(".{suffix}")))
}

async fn redirect_allowed(url: &Url) -> bool {
    if !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return false;
    }
    let Some(host) = url.host_str() else {
        return false;
    };
    let host = host.trim_start_matches('[').trim_end_matches(']');
    if let Ok(address) = host.parse::<IpAddr>() {
        return permitted_address(address, host);
    }
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    if !public_hostname(&host) {
        return false;
    }
    let Ok(addresses) = tokio::net::lookup_host((host.as_str(), 443)).await else {
        return false;
    };
    let mut resolved = false;
    for address in addresses {
        resolved = true;
        if !permitted_address(address.ip(), &host) {
            return false;
        }
    }
    resolved
}

pub(crate) async fn get_range(
    client: &Client,
    url: &str,
    user_agent: &str,
    start: u64,
    end: u64,
) -> Result<Response> {
    let mut current = Url::parse(url).map_err(|_| Error::Url)?;
    if !matches!(current.scheme(), "http" | "https")
        || !current.username().is_empty()
        || current.password().is_some()
    {
        return Err(Error::Url);
    }
    for hop in 0..=MAX_REDIRECTS {
        let response = client
            .get(current.clone())
            .header(header::RANGE, format!("bytes={start}-{end}"))
            .header(header::ACCEPT_ENCODING, "identity")
            .header(header::USER_AGENT, user_agent)
            .send()
            .await
            .map_err(crate::net)?;
        let status = response.status();
        if !matches!(status.as_u16(), 301 | 302 | 303 | 307 | 308) {
            return Ok(response);
        }
        let Some(location) = response.headers().get(header::LOCATION) else {
            return Ok(response);
        };
        if hop == MAX_REDIRECTS {
            return Err(Error::Status(status.as_u16()));
        }
        let location = location.to_str().map_err(|_| Error::Shape)?;
        let next = current.join(location).map_err(|_| Error::Url)?;
        if !redirect_allowed(&next).await {
            return Err(Error::Url);
        }
        current = next;
    }
    Err(Error::Status(302))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn media_targets_stay_public() {
        assert!(!permitted_address(
            "127.0.0.1".parse().unwrap(),
            "example.com"
        ));
        assert!(!permitted_address(
            "10.0.0.1".parse().unwrap(),
            "example.com"
        ));
        assert!(!permitted_address("::1".parse().unwrap(), "example.com"));
        assert!(permitted_address(
            "110.242.68.66".parse().unwrap(),
            "example.com"
        ));
        assert!(permitted_address(
            "198.18.0.1".parse().unwrap(),
            "example.com"
        ));
        assert!(trusted_host("v26-reading-video.qznovelvod.com"));
        assert!(!trusted_host("evil.example.com"));
    }
}
