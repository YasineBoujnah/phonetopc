use std::fs;
use std::io::BufReader;
use std::path::Path;
use std::sync::Arc;

use lanlink_protocol::sha256_hex;
use rcgen::{CertificateParams, DnType, KeyPair, SanType};
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use rustls::ServerConfig as RustlsServerConfig;

use crate::error::{CoreError, CoreResult};

#[derive(Clone)]
pub struct TlsIdentity {
    pub cert_pem: String,
    pub key_pem: String,
    pub fingerprint_sha256: String,
    pub rustls_config: Arc<RustlsServerConfig>,
}

pub fn load_or_generate_tls(tls_dir: &Path, extra_sans: &[String]) -> CoreResult<TlsIdentity> {
    let _ = rustls::crypto::ring::default_provider().install_default();
    fs::create_dir_all(tls_dir)?;
    let cert_path = tls_dir.join("cert.pem");
    let key_path = tls_dir.join("key.pem");

    let (cert_pem, key_pem) = if cert_path.exists() && key_path.exists() {
        (fs::read_to_string(&cert_path)?, fs::read_to_string(&key_path)?)
    } else {
        let (cert, key) = generate_self_signed(extra_sans)?;
        fs::write(&cert_path, &cert)?;
        fs::write(&key_path, &key)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&key_path, fs::Permissions::from_mode(0o600));
        }
        (cert, key)
    };

    build_tls_identity(cert_pem, key_pem)
}

pub fn generate_self_signed(extra_sans: &[String]) -> CoreResult<(String, String)> {
    let mut params = CertificateParams::default();
    params
        .distinguished_name
        .push(DnType::CommonName, "LANLink Local Device");
    params.subject_alt_names.push(SanType::DnsName(
        "localhost"
            .try_into()
            .map_err(|e| CoreError::Internal(format!("invalid SAN: {e}")))?,
    ));
    params
        .subject_alt_names
        .push(SanType::IpAddress("127.0.0.1".parse().unwrap()));

    for san in extra_sans {
        if let Ok(ip) = san.parse() {
            params.subject_alt_names.push(SanType::IpAddress(ip));
        } else if let Ok(dns) = san.clone().try_into() {
            params.subject_alt_names.push(SanType::DnsName(dns));
        }
    }

    let key_pair = KeyPair::generate().map_err(|e| CoreError::Internal(format!("rcgen key: {e}")))?;
    let cert = params
        .self_signed(&key_pair)
        .map_err(|e| CoreError::Internal(format!("rcgen cert: {e}")))?;
    Ok((cert.pem(), key_pair.serialize_pem()))
}

pub fn build_tls_identity(cert_pem: String, key_pem: String) -> CoreResult<TlsIdentity> {
    let _ = rustls::crypto::ring::default_provider().install_default();
    let certs: Vec<CertificateDer<'static>> =
        rustls_pemfile::certs(&mut BufReader::new(cert_pem.as_bytes()))
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| CoreError::Internal(format!("parse cert pem: {e}")))?;
    let first_cert = certs
        .first()
        .ok_or_else(|| CoreError::Internal("no certificate found in cert.pem".into()))?;
    let fingerprint_sha256 = sha256_hex(first_cert.as_ref());

    let key: PrivateKeyDer<'static> =
        rustls_pemfile::private_key(&mut BufReader::new(key_pem.as_bytes()))
            .map_err(|e| CoreError::Internal(format!("parse key pem: {e}")))?
            .ok_or_else(|| CoreError::Internal("no private key found in key.pem".into()))?;

    let config = RustlsServerConfig::builder()
        .with_no_client_auth()
        .with_single_cert(certs, key)
        .map_err(|e| CoreError::Internal(format!("rustls config: {e}")))?;

    Ok(TlsIdentity {
        cert_pem,
        key_pem,
        fingerprint_sha256,
        rustls_config: Arc::new(config),
    })
}
