//! A paired destination exports its capability only through explicit link methods.
use crate::{Error, Invitation, Route, routes::classify_origin};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};

/// Other addresses a link may carry, such as a tailnet beside the local network.
const MAX_ALTERNATES: usize = 4;

#[derive(Clone, Debug)]
pub struct PairedTarget {
    origin: String,
    invitation: Invitation,
    /// More addresses of the same host, tried beside `origin` so one code works
    /// at home and away. Links from older hosts have none.
    alternates: Vec<String>,
}
impl PairedTarget {
    /// Import a bounded private export; capabilities never appear in errors.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn read_link_file(path: &std::path::Path) -> Result<Self, Error> {
        use std::io::Read;
        let file = std::fs::File::open(path).map_err(|_| Error::Invitation)?;
        if !file.metadata().map_err(|_| Error::Invitation)?.is_file() {
            return Err(Error::Invitation);
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            file.set_permissions(std::fs::Permissions::from_mode(0o600))
                .map_err(|_| Error::Invitation)?;
        }
        let mut bytes = zeroize::Zeroizing::new(String::new());
        file.take(2049)
            .read_to_string(&mut bytes)
            .map_err(|_| Error::Invitation)?;
        if bytes.len() > 2048 {
            return Err(Error::Invitation);
        }
        Self::parse_link(bytes.trim())
    }

    pub fn new(origin: &str, invitation: Invitation) -> Result<Self, Error> {
        Ok(Self {
            origin: normalized_origin(origin)?,
            invitation,
            alternates: vec![],
        })
    }
    /// One address of an already-paired host. Plain HTTP is allowed on private
    /// addresses because only Noise records ever cross this socket.
    pub fn for_route(origin: &str, invitation: Invitation) -> Result<Self, Error> {
        Ok(Self {
            origin: crate::normalized_route_origin(origin)?,
            invitation,
            alternates: vec![],
        })
    }
    /// Add other addresses of this host. Invalid, repeated and excess ones are dropped.
    pub fn with_alternates<I, S>(mut self, origins: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        for origin in origins {
            #[cfg(not(target_arch = "wasm32"))]
            let normalized = crate::normalized_route_origin(origin.as_ref());
            // A browser loads the app itself, so only HTTPS addresses can serve it.
            #[cfg(target_arch = "wasm32")]
            let normalized = normalized_origin(origin.as_ref());
            let Ok(origin) = normalized else { continue };
            if self.alternates.len() < MAX_ALTERNATES
                && origin != self.origin
                && !self.alternates.contains(&origin)
            {
                self.alternates.push(origin);
            }
        }
        self
    }
    pub fn alternates(&self) -> &[String] {
        &self.alternates
    }
    /// Every address in the link, the primary one first.
    pub fn routes(&self) -> Vec<Route> {
        std::iter::once(&self.origin)
            .chain(&self.alternates)
            .map(|origin| Route {
                kind: classify_origin(origin),
                origin: origin.clone(),
            })
            .collect()
    }
    pub fn parse_link(link: &str) -> Result<Self, Error> {
        if link.len() > 2048 {
            return Err(Error::Endpoint);
        }
        let mut url = url::Url::parse(link).map_err(|_| Error::Endpoint)?;
        let fragment = url.fragment().ok_or(Error::Invitation)?.to_owned();
        let mut parts = fragment.split('&');
        let pair = parts.next().unwrap_or_default();
        let invitation = Invitation::parse_fragment(&format!("#{pair}"))?;
        let alternates = parts
            .find_map(|part| part.strip_prefix("via="))
            .map(parse_alternates)
            .unwrap_or_default();
        url.set_fragment(None);
        // A native client can pair over LAN or a tailnet. A browser still has
        // to load its application from a trusted HTTPS origin.
        #[cfg(not(target_arch = "wasm32"))]
        let target = Self::for_route(url.as_str(), invitation)?;
        #[cfg(target_arch = "wasm32")]
        let target = Self::new(url.as_str(), invitation)?;
        Ok(target.with_alternates(alternates))
    }
    pub fn origin(&self) -> &str {
        &self.origin
    }
    pub fn invitation(&self) -> &Invitation {
        &self.invitation
    }
    pub fn socket_url(&self) -> String {
        let scheme = if self.origin.starts_with("https:") {
            "wss"
        } else {
            "ws"
        };
        format!(
            "{scheme}{}{}{}",
            &self.origin[self.origin.find(':').unwrap()..],
            "/api/paired-rpc/",
            self.invitation.id.as_str()
        )
    }
    /// Private export. Do not log or put the resulting link in ordinary settings.
    pub fn export_link(&self) -> Result<String, Error> {
        let mut link = format!("{}/{}", self.origin, self.invitation.fragment()?);
        if !self.alternates.is_empty() {
            let via = serde_json::to_vec(&self.alternates).map_err(|_| Error::Invitation)?;
            link.push_str("&via=");
            link.push_str(&URL_SAFE_NO_PAD.encode(via));
        }
        Ok(link)
    }
}

fn parse_alternates(encoded: &str) -> Vec<String> {
    if encoded.len() > 1024 {
        return vec![];
    }
    URL_SAFE_NO_PAD
        .decode(encoded)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Vec<String>>(&bytes).ok())
        .unwrap_or_default()
}

/// Validate a public application origin without creating or exporting a capability.
pub fn normalized_origin(origin: &str) -> Result<String, Error> {
    let mut url = url::Url::parse(origin).map_err(|_| Error::Endpoint)?;
    if !url.username().is_empty()
        || url.password().is_some()
        || url.host_str().is_none()
        || url.path() != "/"
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(Error::Endpoint);
    }
    let scheme = match url.scheme() {
        "https" | "wss" => "https",
        "http" | "ws" => "http",
        _ => return Err(Error::Endpoint),
    };
    // Remote app bundles must arrive over trusted TLS. Local development can
    // use HTTP while Noise still authenticates and encrypts the RPC session.
    if scheme == "http" && !matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]")) {
        return Err(Error::Endpoint);
    }
    url.set_scheme(scheme).map_err(|_| Error::Endpoint)?;
    Ok(url.origin().ascii_serialization())
}
