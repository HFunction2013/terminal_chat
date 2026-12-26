//! Server certificate support for the handshake.
//!
//! The ECDH handshake alone only protects against passive eavesdropping. When
//! the client enables `VERIFY_SERVER_CERTIFICATE`, the server also presents an
//! X.509 certificate and signs the handshake transcript with its private key.
//! The client then verifies both the certificate chain (against
//! `SERVER_CA_CERTIFICATE` or the built-in Mozilla roots) and the transcript
//! signature, which binds the certificate to the ephemeral ECDH keys and
//! prevents a machine-in-the-middle from substituting its own keys.

use anyhow::{Context, Result, anyhow, bail};
use ring::rand::SystemRandom;
use ring::signature::{EcdsaKeyPair, Ed25519KeyPair, RsaKeyPair};
use rustls_pki_types::pem::PemObject;
use rustls_pki_types::{CertificateDer, PrivateKeyDer, ServerName, TrustAnchor, UnixTime};
use webpki::anchor_from_trusted_cert;
use webpki::{EndEntityCert, KeyUsage};

const CERT_HANDSHAKE_CONTEXT: &[u8] = b"terminal_chat/server-cert/v1";

/// Build the transcript signed by the server certificate key.
///
/// Length prefixes keep the two public keys unambiguous in the transcript.
#[must_use]
pub fn certificate_transcript(client_public: &[u8], server_public: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(
        CERT_HANDSHAKE_CONTEXT.len() + 8 + client_public.len() + server_public.len(),
    );
    out.extend_from_slice(CERT_HANDSHAKE_CONTEXT);
    out.extend_from_slice(&(client_public.len() as u32).to_be_bytes());
    out.extend_from_slice(client_public);
    out.extend_from_slice(&(server_public.len() as u32).to_be_bytes());
    out.extend_from_slice(server_public);
    out
}

enum SigningKey {
    Ed25519(Ed25519KeyPair),
    EcdsaP256(EcdsaKeyPair),
    Rsa(RsaKeyPair),
}

/// A loaded server certificate chain and matching private key.
pub struct ServerIdentity {
    chain: Vec<CertificateDer<'static>>,
    key: SigningKey,
}

impl ServerIdentity {
    /// Load a PEM certificate chain (leaf first) and a PKCS#8 private key.
    ///
    /// Supported keys are Ed25519, ECDSA P-256, and RSA in `PRIVATE KEY`
    /// (PKCS#8) form.
    pub fn from_pem(cert_pem: &str, key_pem: &str) -> Result<Self> {
        let chain: Vec<CertificateDer<'static>> =
            CertificateDer::pem_slice_iter(cert_pem.as_bytes())
                .collect::<Result<Vec<_>, _>>()
                .context("failed to parse certificate PEM")?;
        if chain.is_empty() {
            bail!("certificate PEM contains no CERTIFICATE block");
        }
        let key: PrivateKeyDer<'static> = PrivateKeyDer::from_pem_slice(key_pem.as_bytes())
            .map_err(|e| anyhow!("failed to parse private key PEM: {e}"))?;
        let der = key.secret_der();
        let rng = SystemRandom::new();
        let signing = if let Ok(pair) = Ed25519KeyPair::from_pkcs8(der) {
            SigningKey::Ed25519(pair)
        } else if let Ok(pair) =
            EcdsaKeyPair::from_pkcs8(&ring::signature::ECDSA_P256_SHA256_ASN1_SIGNING, der, &rng)
        {
            SigningKey::EcdsaP256(pair)
        } else if let Ok(pair) = RsaKeyPair::from_pkcs8(der) {
            SigningKey::Rsa(pair)
        } else {
            bail!("unsupported private key (use PKCS#8 Ed25519, ECDSA P-256, or RSA)");
        };
        Ok(Self { chain, key: signing })
    }

    /// Leaf certificate DER bytes.
    #[must_use]
    pub fn leaf(&self) -> &[u8] {
        self.chain[0].as_ref()
    }

    /// Intermediate certificates, excluding the leaf.
    #[must_use]
    pub fn intermediates(&self) -> Vec<Vec<u8>> {
        self.chain.iter().skip(1).map(|c| c.as_ref().to_vec()).collect()
    }

    /// Sign a handshake transcript with the private key.
    pub fn sign(&self, transcript: &[u8]) -> Result<Vec<u8>> {
        let rng = SystemRandom::new();
        match &self.key {
            SigningKey::Ed25519(key) => Ok(key.sign(transcript).as_ref().to_vec()),
            SigningKey::EcdsaP256(key) => {
                let sig =
                    key.sign(&rng, transcript).map_err(|e| anyhow!("ECDSA signing failed: {e}"))?;
                Ok(sig.as_ref().to_vec())
            }
            SigningKey::Rsa(key) => {
                let mut sig = vec![0u8; key.public().modulus_len()];
                key.sign(&ring::signature::RSA_PKCS1_SHA256, &rng, transcript, &mut sig)
                    .map_err(|e| anyhow!("RSA signing failed: {e}"))?;
                Ok(sig)
            }
        }
    }
}

/// Verify a server certificate chain and the signed handshake transcript.
///
/// `ca_pem` holds trusted CA certificates; when `None`, the compiled-in
/// Mozilla root set is used. `server_host` is checked against the certificate
/// SAN (DNS name or IP address).
pub fn verify_server_identity(
    leaf_der: &[u8],
    intermediates: &[Vec<u8>],
    signature: &[u8],
    transcript: &[u8],
    server_host: &str,
    ca_pem: Option<&str>,
) -> Result<()> {
    if leaf_der.is_empty() {
        bail!("server did not present a certificate");
    }
    if signature.is_empty() {
        bail!("server did not sign the handshake transcript");
    }
    let leaf = CertificateDer::from(leaf_der.to_vec());
    let leaf_cert =
        EndEntityCert::try_from(&leaf).map_err(|e| anyhow!("invalid server certificate: {e}"))?;
    let intermediates: Vec<CertificateDer<'static>> =
        intermediates.iter().map(|der| CertificateDer::from(der.clone())).collect();
    let server_name = ServerName::try_from(server_host.to_string())
        .map_err(|e| anyhow!("invalid server host `{server_host}`: {e}"))?;

    let anchors: Vec<TrustAnchor<'static>> = if let Some(pem) = ca_pem {
        let certs: Vec<CertificateDer<'static>> = CertificateDer::pem_slice_iter(pem.as_bytes())
            .collect::<Result<Vec<_>, _>>()
            .context("failed to parse CA certificate PEM")?;
        if certs.is_empty() {
            bail!("CA certificate PEM contains no CERTIFICATE block");
        }
        certs
            .iter()
            .map(|cert| {
                anchor_from_trusted_cert(cert)
                    .map(|anchor| anchor.to_owned())
                    .map_err(|e| anyhow!("invalid CA certificate: {e}"))
            })
            .collect::<Result<Vec<_>>>()?
    } else {
        webpki_roots::TLS_SERVER_ROOTS.to_vec()
    };

    leaf_cert
        .verify_for_usage(
            webpki::ALL_VERIFICATION_ALGS,
            &anchors,
            &intermediates,
            UnixTime::now(),
            KeyUsage::server_auth(),
            None,
            None,
        )
        .map_err(|e| anyhow!("server certificate validation failed: {e}"))?;
    leaf_cert
        .verify_is_valid_for_subject_name(&server_name)
        .map_err(|e| anyhow!("server certificate does not match `{server_host}`: {e}"))?;

    let mut last_err = None;
    for alg in webpki::ALL_VERIFICATION_ALGS {
        match leaf_cert.verify_signature(*alg, transcript, signature) {
            Ok(()) => return Ok(()),
            Err(e) => last_err = Some(e),
        }
    }
    Err(anyhow!(
        "server handshake signature verification failed{}",
        last_err.map(|e| format!(": {e}")).unwrap_or_default()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    const CA_PEM: &str = include_str!("../testdata/ca.pem");
    const SERVER_PEM: &str = include_str!("../testdata/server.pem");
    const SERVER_KEY_PEM: &str = include_str!("../testdata/server-key.pem");

    fn transcript() -> Vec<u8> {
        certificate_transcript(&[1u8; 32], &[2u8; 32])
    }

    #[test]
    fn signed_certificate_verifies_for_loopback_hosts() {
        let identity = ServerIdentity::from_pem(SERVER_PEM, SERVER_KEY_PEM).unwrap();
        let msg = transcript();
        let sig = identity.sign(&msg).unwrap();
        for host in ["localhost", "127.0.0.1"] {
            verify_server_identity(
                identity.leaf(),
                &identity.intermediates(),
                &sig,
                &msg,
                host,
                Some(CA_PEM),
            )
            .unwrap_or_else(|e| panic!("{host}: {e}"));
        }
    }

    #[test]
    fn wrong_host_or_tampered_signature_is_rejected() {
        let identity = ServerIdentity::from_pem(SERVER_PEM, SERVER_KEY_PEM).unwrap();
        let msg = transcript();
        let sig = identity.sign(&msg).unwrap();
        assert!(
            verify_server_identity(identity.leaf(), &[], &sig, &msg, "example.com", Some(CA_PEM))
                .is_err()
        );

        let mut bad = sig.clone();
        bad[0] ^= 0xff;
        assert!(
            verify_server_identity(identity.leaf(), &[], &bad, &msg, "localhost", Some(CA_PEM))
                .is_err()
        );

        let other = certificate_transcript(&[9u8; 32], &[2u8; 32]);
        assert!(
            verify_server_identity(identity.leaf(), &[], &sig, &other, "localhost", Some(CA_PEM))
                .is_err()
        );
    }

    #[test]
    fn missing_certificate_or_trust_anchor_fails() {
        let identity = ServerIdentity::from_pem(SERVER_PEM, SERVER_KEY_PEM).unwrap();
        let msg = transcript();
        let sig = identity.sign(&msg).unwrap();
        assert!(verify_server_identity(&[], &[], &sig, &msg, "localhost", Some(CA_PEM)).is_err());
        assert!(
            verify_server_identity(identity.leaf(), &[], &sig, &msg, "localhost", None).is_err()
        );
        assert!(ServerIdentity::from_pem("", SERVER_KEY_PEM).is_err());
    }
}
