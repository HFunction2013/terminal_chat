//! Framed TCP transport with end-to-end payload encryption.
//!
//! The wire format is a custom frame: `[type u8][len u32 BE][payload]`. This
//! crate owns that format for both the client and the server so the two sides
//! cannot drift apart, and it is the single place where payloads are encrypted:
//! callers hand over plaintext prost bytes and never touch the cipher.
//!
//! Handshake frames (`CONNECT_REQUEST` / `CONNECT_RESPONSE`) travel in clear
//! because they are what carries the ECDH public keys; every other frame is
//! sealed with AES-256-GCM under a per-direction session key derived from the
//! X25519 shared secret. A data frame that would have to go out unencrypted is
//! rejected instead of being sent in clear.
//!
//! Security boundary: the ECDH exchange protects against passive eavesdropping
//! on the session payloads. It does not authenticate the peer, so an active
//! machine-in-the-middle that rewrites the plaintext handshake is not
//! detected, and the handshake fields themselves (username, program version,
//! system info) are visible on the wire.

pub mod cert;

use aes_gcm::aead::{Aead, AeadCore, OsRng, Payload};
use aes_gcm::{Aes256Gcm, KeyInit};
use anyhow::{Context, Result, anyhow, bail};
use hkdf::Hkdf;
use sha2::Sha256;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::Arc;
use x25519_dalek::{PublicKey, StaticSecret};

/// Frame message types (byte 1 of every frame).
pub mod frame_type {
    /// Data packet (`models.packet.Packet`).
    pub const PACKET: u8 = 1;
    /// Handshake request (`connect.ConnectRequest`).
    pub const CONNECT_REQUEST: u8 = 2;
    /// Handshake response (`connect.ConnectResponse`).
    pub const CONNECT_RESPONSE: u8 = 3;
    /// Disconnect request (`connection.session.DisconnectRequest`).
    pub const DISCONNECT_REQUEST: u8 = 4;
    /// Disconnect response (`connection.session.DisconnectResponse`).
    pub const DISCONNECT_RESPONSE: u8 = 5;
    /// Server shutdown notice, sent before the server closes the socket
    /// (`connection.session.DisconnectResponse` carrying the reason).
    pub const SERVER_SHUTDOWN: u8 = 6;
    /// Encrypted post-handshake password authentication request
    /// (`connect.ConnectAuthRequest`).
    pub const AUTH_REQUEST: u8 = 7;
    /// Encrypted post-handshake password authentication response
    /// (`connect.ConnectAuthResponse`).
    pub const AUTH_RESPONSE: u8 = 8;

    /// Whether this frame type belongs to the plaintext handshake phase.
    #[must_use]
    pub fn is_handshake(ty: u8) -> bool {
        matches!(ty, CONNECT_REQUEST | CONNECT_RESPONSE)
    }
}

/// Largest accepted frame payload (encrypted frames include nonce and tag).
const MAX_FRAME_LEN: usize = 64 * 1024 * 1024;
/// AES-GCM nonce length in bytes.
const NONCE_LEN: usize = 12;
/// AES-GCM authentication tag length in bytes.
const TAG_LEN: usize = 16;
/// X25519 public key length in bytes.
pub const PUBLIC_KEY_LEN: usize = 32;
/// Session key length in bytes (AES-256).
pub const SESSION_KEY_LEN: usize = 32;

const INFO_CLIENT_TO_SERVER: &[u8] = b"terminal_chat/aes-256-gcm/c2s";
const INFO_SERVER_TO_CLIENT: &[u8] = b"terminal_chat/aes-256-gcm/s2c";

/// An ephemeral X25519 key pair used for one handshake.
pub struct Handshake {
    secret: StaticSecret,
    public: [u8; PUBLIC_KEY_LEN],
}

impl Handshake {
    /// Generate a fresh ephemeral key pair.
    #[must_use]
    pub fn generate() -> Self {
        let secret = StaticSecret::random_from_rng(OsRng);
        let public = PublicKey::from(&secret).to_bytes();
        Self { secret, public }
    }

    /// This side's public key bytes, to be embedded in the handshake frame.
    #[must_use]
    pub fn public_bytes(&self) -> [u8; PUBLIC_KEY_LEN] {
        self.public
    }

    /// Compute the raw X25519 shared secret with the peer public key.
    pub fn shared_secret(self, peer_public: &[u8]) -> Result<[u8; PUBLIC_KEY_LEN]> {
        if peer_public.len() != PUBLIC_KEY_LEN {
            bail!(
                "invalid ECDH public key length {} (expected {PUBLIC_KEY_LEN})",
                peer_public.len()
            );
        }
        let mut bytes = [0u8; PUBLIC_KEY_LEN];
        bytes.copy_from_slice(peer_public);
        let shared = self.secret.diffie_hellman(&PublicKey::from(bytes));
        // An all-zero secret means a low-order peer key: reject it.
        if shared.as_bytes().iter().all(|b| *b == 0) {
            bail!("degenerate ECDH shared secret rejected");
        }
        Ok(*shared.as_bytes())
    }
}

/// Direction-separated session keys derived from one handshake.
#[derive(Clone)]
pub struct SessionKeys {
    /// Key for frames travelling client → server.
    pub client_to_server: [u8; SESSION_KEY_LEN],
    /// Key for frames travelling server → client.
    pub server_to_client: [u8; SESSION_KEY_LEN],
}

/// Derive both session keys, binding them to the handshake transcript.
///
/// The transcript salt fixes the key to this exact pair of public keys, so the
/// same shared secret always yields the same pair of keys on both sides.
pub fn derive_session_keys(
    shared: &[u8],
    client_public: &[u8],
    server_public: &[u8],
) -> Result<SessionKeys> {
    if shared.len() != PUBLIC_KEY_LEN {
        bail!("invalid shared secret length {}", shared.len());
    }
    if client_public.len() != PUBLIC_KEY_LEN || server_public.len() != PUBLIC_KEY_LEN {
        bail!("invalid ECDH public key length in transcript");
    }
    let mut salt = Vec::with_capacity(PUBLIC_KEY_LEN * 2);
    salt.extend_from_slice(client_public);
    salt.extend_from_slice(server_public);

    let hk = Hkdf::<Sha256>::new(Some(&salt), shared);
    let mut client_to_server = [0u8; SESSION_KEY_LEN];
    let mut server_to_client = [0u8; SESSION_KEY_LEN];
    hk.expand(INFO_CLIENT_TO_SERVER, &mut client_to_server)
        .map_err(|_| anyhow!("HKDF expand failed for client→server key"))?;
    hk.expand(INFO_SERVER_TO_CLIENT, &mut server_to_client)
        .map_err(|_| anyhow!("HKDF expand failed for server→client key"))?;

    Ok(SessionKeys { client_to_server, server_to_client })
}

/// An AES-256-GCM session cipher for one direction.
pub struct SessionCipher {
    cipher: Aes256Gcm,
}

impl SessionCipher {
    /// Build a cipher from a 32-byte session key.
    #[must_use]
    pub fn new(key: &[u8; SESSION_KEY_LEN]) -> Self {
        Self { cipher: Aes256Gcm::new(key.into()) }
    }

    /// Seal `plaintext` with a fresh random nonce; output is `nonce || ciphertext`.
    fn seal(&self, aad: &[u8], plaintext: &[u8]) -> Result<Vec<u8>> {
        let nonce = Aes256Gcm::generate_nonce(&mut OsRng);
        let ciphertext = self
            .cipher
            .encrypt(&nonce, Payload { msg: plaintext, aad })
            .map_err(|_| anyhow!("AES-256-GCM encryption failed"))?;
        let mut out = Vec::with_capacity(NONCE_LEN + ciphertext.len());
        out.extend_from_slice(nonce.as_slice());
        out.extend_from_slice(&ciphertext);
        Ok(out)
    }

    /// Open `nonce || ciphertext`, authenticating it against `aad`.
    fn open(&self, aad: &[u8], sealed: &[u8]) -> Result<Vec<u8>> {
        if sealed.len() < NONCE_LEN + TAG_LEN {
            bail!("encrypted frame too short: {} bytes", sealed.len());
        }
        let (nonce, ciphertext) = sealed.split_at(NONCE_LEN);
        self.cipher
            .decrypt(nonce.into(), Payload { msg: ciphertext, aad })
            .map_err(|_| anyhow!("AES-256-GCM decryption failed (tampered frame or wrong key)"))
    }
}

/// Write one frame, encrypting the payload unless it is a handshake frame.
///
/// `cipher` is required for any non-handshake frame; without it the frame is
/// refused rather than written in clear text.
pub fn write_frame<W: Write>(
    writer: &mut W,
    ty: u8,
    bytes: &[u8],
    cipher: Option<&SessionCipher>,
) -> Result<()> {
    let body = if frame_type::is_handshake(ty) {
        if cipher.is_some() {
            bail!("refusing to send handshake frame {ty} on an encrypted session");
        }
        bytes.to_vec()
    } else {
        let cipher = cipher.ok_or_else(|| {
            anyhow!("refusing to send frame type {ty} without session encryption")
        })?;
        cipher.seal(&[ty], bytes)?
    };
    writer.write_all(&[ty])?;
    writer.write_all(&(body.len() as u32).to_be_bytes())?;
    writer.write_all(&body)?;
    Ok(())
}

/// Read one frame, decrypting the payload unless it is a handshake frame.
///
/// A non-handshake frame that arrives before a session key exists, or that
/// fails authentication, is an error.
pub fn read_frame<R: Read>(
    reader: &mut R,
    cipher: Option<&SessionCipher>,
) -> Result<(u8, Vec<u8>)> {
    let mut type_buf = [0u8; 1];
    reader.read_exact(&mut type_buf)?;
    let ty = type_buf[0];
    let mut len_buf = [0u8; 4];
    reader.read_exact(&mut len_buf)?;
    let len = u32::from_be_bytes(len_buf) as usize;
    if len > MAX_FRAME_LEN {
        bail!("frame too large: {len}");
    }
    let mut body = vec![0u8; len];
    reader.read_exact(&mut body)?;

    if frame_type::is_handshake(ty) {
        if cipher.is_some() {
            bail!("received handshake frame {ty} on an encrypted session");
        }
        return Ok((ty, body));
    }
    let cipher = cipher
        .ok_or_else(|| anyhow!("received frame type {ty} before the session key was negotiated"))?;
    Ok((ty, cipher.open(&[ty], &body)?))
}

/// A TCP connection that speaks the encrypted frame format.
///
/// Wrapping the stream keeps the read and write ciphers together with the
/// socket, so a caller cannot hand a plugin a bare `TcpStream` and bypass
/// encryption.
pub struct TcpFramed {
    stream: TcpStream,
    read_cipher: Option<Arc<SessionCipher>>,
    write_cipher: Option<Arc<SessionCipher>>,
}

impl TcpFramed {
    /// Wrap a freshly accepted or connected stream; no session key yet.
    #[must_use]
    pub fn new(stream: TcpStream) -> Self {
        Self { stream, read_cipher: None, write_cipher: None }
    }

    /// Clone the underlying stream and both direction ciphers.
    ///
    /// Call it after the handshake so the clone inherits the session ciphers;
    /// both halves then encrypt and decrypt with the same keys.
    pub fn try_clone(&self) -> Result<Self> {
        Ok(Self {
            stream: self.stream.try_clone().context("failed to clone TCP stream")?,
            read_cipher: self.read_cipher.clone(),
            write_cipher: self.write_cipher.clone(),
        })
    }

    /// Install the negotiated per-direction ciphers.
    pub fn install_ciphers(&mut self, read: Arc<SessionCipher>, write: Arc<SessionCipher>) {
        self.read_cipher = Some(read);
        self.write_cipher = Some(write);
    }

    /// Whether a session key is active on this connection.
    #[must_use]
    pub fn is_encrypted(&self) -> bool {
        self.read_cipher.is_some() && self.write_cipher.is_some()
    }

    /// Read one frame (decrypting non-handshake frames).
    pub fn read_frame(&mut self) -> Result<(u8, Vec<u8>)> {
        read_frame(&mut self.stream, self.read_cipher.as_deref())
    }

    /// Write one frame (encrypting non-handshake frames).
    pub fn write_frame(&mut self, ty: u8, bytes: &[u8]) -> Result<()> {
        write_frame(&mut self.stream, ty, bytes, self.write_cipher.as_deref())
    }

    /// Borrow the socket (for `set_read_timeout`, `peer_addr`, and friends).
    pub fn stream(&self) -> &TcpStream {
        &self.stream
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn paired_keys() -> (SessionKeys, [u8; PUBLIC_KEY_LEN], [u8; PUBLIC_KEY_LEN]) {
        let client = Handshake::generate();
        let server = Handshake::generate();
        let client_public = client.public_bytes();
        let server_public = server.public_bytes();
        let shared_client = client.shared_secret(&server_public).unwrap();
        let shared_server = server.shared_secret(&client_public).unwrap();
        assert_eq!(shared_client, shared_server, "both sides derive the same secret");
        let keys = derive_session_keys(&shared_client, &client_public, &server_public).unwrap();
        let keys_peer =
            derive_session_keys(&shared_server, &client_public, &server_public).unwrap();
        assert_eq!(keys.client_to_server, keys_peer.client_to_server);
        assert_eq!(keys.server_to_client, keys_peer.server_to_client);
        assert_ne!(keys.client_to_server, keys.server_to_client, "directions are separated");
        (keys, client_public, server_public)
    }

    #[test]
    fn handshake_derives_matching_keys() {
        paired_keys();
    }

    #[test]
    fn encrypted_roundtrip_hides_plaintext() {
        let (keys, _, _) = paired_keys();
        let sender = SessionCipher::new(&keys.client_to_server);
        let receiver = SessionCipher::new(&keys.client_to_server);

        let plaintext = b"secret-channel-payload-abcdefghijklmnop".to_vec();
        let mut wire = Vec::new();
        write_frame(&mut wire, frame_type::PACKET, &plaintext, Some(&sender)).unwrap();

        // Nothing past the frame header may contain the plaintext.
        assert!(
            !wire.windows(plaintext.len()).any(|w| w == plaintext.as_slice()),
            "ciphertext must not contain the plaintext"
        );

        let mut reader = Cursor::new(wire);
        let (ty, out) = read_frame(&mut reader, Some(&receiver)).unwrap();
        assert_eq!(ty, frame_type::PACKET);
        assert_eq!(out, plaintext);
    }

    #[test]
    fn each_frame_uses_a_fresh_nonce() {
        let (keys, _, _) = paired_keys();
        let cipher = SessionCipher::new(&keys.client_to_server);
        let mut a = Vec::new();
        let mut b = Vec::new();
        write_frame(&mut a, frame_type::PACKET, b"same payload", Some(&cipher)).unwrap();
        write_frame(&mut b, frame_type::PACKET, b"same payload", Some(&cipher)).unwrap();
        assert_ne!(a, b, "random nonces must make identical payloads differ");
    }

    #[test]
    fn refuses_plaintext_data_frame() {
        let mut wire = Vec::new();
        let err = write_frame(&mut wire, frame_type::PACKET, b"leak", None).unwrap_err();
        assert!(err.to_string().contains("without session encryption"), "{err}");
        assert!(wire.is_empty(), "nothing may be written when encryption is missing");
    }

    #[test]
    fn handshake_frames_stay_plaintext() {
        let mut wire = Vec::new();
        write_frame(&mut wire, frame_type::CONNECT_REQUEST, b"handshake", None).unwrap();
        let mut reader = Cursor::new(wire);
        let (ty, body) = read_frame(&mut reader, None).unwrap();
        assert_eq!(ty, frame_type::CONNECT_REQUEST);
        assert_eq!(body, b"handshake");
    }

    #[test]
    fn tampered_ciphertext_is_rejected() {
        let (keys, _, _) = paired_keys();
        let cipher = SessionCipher::new(&keys.client_to_server);
        let mut wire = Vec::new();
        write_frame(&mut wire, frame_type::PACKET, b"payload", Some(&cipher)).unwrap();
        let last = wire.len() - 1;
        wire[last] ^= 0x01;
        let mut reader = Cursor::new(wire);
        assert!(read_frame(&mut reader, Some(&cipher)).is_err());
    }

    #[test]
    fn frame_type_is_authenticated() {
        let (keys, _, _) = paired_keys();
        let cipher = SessionCipher::new(&keys.client_to_server);
        let mut wire = Vec::new();
        write_frame(&mut wire, frame_type::PACKET, b"payload", Some(&cipher)).unwrap();
        // Flip the type byte to another data frame type; AAD binding must reject it.
        wire[0] = frame_type::DISCONNECT_REQUEST;
        let mut reader = Cursor::new(wire);
        assert!(read_frame(&mut reader, Some(&cipher)).is_err());
    }

    #[test]
    fn mismatched_key_is_rejected() {
        let (client_keys, _, _) = paired_keys();
        let (other_keys, _, _) = paired_keys();
        let sender = SessionCipher::new(&client_keys.client_to_server);
        let wrong = SessionCipher::new(&other_keys.client_to_server);
        let mut wire = Vec::new();
        write_frame(&mut wire, frame_type::PACKET, b"payload", Some(&sender)).unwrap();
        let mut reader = Cursor::new(wire);
        assert!(read_frame(&mut reader, Some(&wrong)).is_err());
    }

    #[test]
    fn rejects_bad_public_key_length() {
        let handshake = Handshake::generate();
        assert!(handshake.shared_secret(&[0u8; 8]).is_err());
    }
}
