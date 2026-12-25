//! Shows and steers a Windows computer over RDP. The protocol itself comes from the IronRDP libraries.
use crate::remote::{connect, odd, wait, Failure, Link, Res};
use crate::{keys, split_user};
use desktop::wire::{Ask, Reason, Start, Tell};
use ironrdp_blocking::Framed;
use ironrdp_connector::connection_activation::ConnectionActivationState;
use ironrdp_connector::sspi::{self, network_client::NetworkClient};
use ironrdp_connector::{ClientConnector, Config, ConnectionOutcome, ConnectionResult, ConnectorError, ConnectorErrorKind, Credentials, DesktopSize, Sequence};
use ironrdp_graphics::image_processing::PixelFormat;
use ironrdp_input::{Database, MouseButton, MousePosition, Operation, Scancode, WheelRotations};
use ironrdp_pdu::{gcc, rdp::capability_sets, rdp::client_info};
use ironrdp_session::{image::DecodedImage, ActiveStage, ActiveStageBuilder, ActiveStageOutput};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use sha2::{Digest, Sha256};
use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::os::fd::AsRawFd;
use std::sync::Arc;

/// A connection that can be asked for just what has arrived already.
struct Sock { s: TcpStream, patient: bool }
impl Read for Sock {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        if self.patient { return self.s.read(b) }
        let n = unsafe { libc::recv(self.s.as_raw_fd(), b.as_mut_ptr().cast(), b.len(), libc::MSG_DONTWAIT) };
        if n < 0 { Err(io::Error::last_os_error()) } else { Ok(n as usize) }
    }
}
impl Write for Sock { fn write(&mut self, b: &[u8]) -> io::Result<usize> { self.s.write(b) } fn flush(&mut self) -> io::Result<()> { self.s.flush() } }
type Tls = rustls::StreamOwned<rustls::ClientConnection, Sock>;

/// Windows computers sign their own certificates, so no authority can vouch for them. The first one seen
/// is remembered instead, and a different one later is reported.
#[derive(Debug)]
struct AnyCertificate(Arc<rustls::crypto::CryptoProvider>);
impl ServerCertVerifier for AnyCertificate {
    fn verify_server_cert(&self, _: &CertificateDer, _: &[CertificateDer], _: &ServerName, _: &[u8], _: UnixTime) -> Result<ServerCertVerified, rustls::Error> { Ok(ServerCertVerified::assertion()) }
    fn verify_tls12_signature(&self, m: &[u8], c: &CertificateDer, d: &rustls::DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> { rustls::crypto::verify_tls12_signature(m, c, d, &self.0.signature_verification_algorithms) }
    fn verify_tls13_signature(&self, m: &[u8], c: &CertificateDer, d: &rustls::DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> { rustls::crypto::verify_tls13_signature(m, c, d, &self.0.signature_verification_algorithms) }
    fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> { self.0.signature_verification_algorithms.supported_schemes() }
}

/// The public key inside a certificate: the bits of its subjectPublicKeyInfo.
fn public_key(cert: &[u8]) -> Option<&[u8]> {
    /// Tag, contents, and what follows.
    fn element(b: &[u8]) -> Option<(u8, &[u8], &[u8])> {
        let (tag, n) = (*b.first()?, *b.get(1)? as usize);
        let (len, at) = if n < 128 { (n, 2) } else {
            let k = n & 127;
            if k == 0 || k > 4 { return None }
            (b.get(2..2 + k)?.iter().fold(0usize, |v, x| v << 8 | *x as usize), 2 + k)
        };
        Some((tag, b.get(at..at.checked_add(len)?)?, &b[at + len..]))
    }
    let mut rest = element(element(cert)?.1)?.1;
    // An optional version, then serial number, signature, issuer, validity and subject come first.
    if rest.first() == Some(&0xa0) { rest = element(rest)?.2 }
    for _ in 0..5 { rest = element(rest)?.2 }
    let (_, info, _) = element(rest)?;
    let (tag, bits, _) = element(element(info)?.2)?;
    (tag == 3 && bits.first() == Some(&0)).then(|| &bits[1..])
}

/// Compares the certificate with the one from last time. Lines are "host fingerprint".
fn check_identity(file: &str, host: &str, cert: &[u8]) -> Res<()> {
    let print: String = Sha256::digest(cert).iter().map(|b| format!("{b:02x}")).collect();
    let known = std::fs::read_to_string(file).unwrap_or_default();
    match known.lines().filter_map(|l| l.rsplit_once(' ')).find(|(h, _)| *h == host) {
        Some((_, p)) if p == print => Ok(()),
        Some(_) => Err(Failure(Reason::NewIdentity, host.into())),
        None => {
            // Not being able to remember it is no reason to refuse.
            if let Err(e) = desktop::app::write_atomic(std::path::Path::new(file), format!("{known}{host} {print}\n").as_bytes()) { eprintln!("rdp: {file}: {e}") }
            Ok(())
        }
    }
}
pub fn forget_identity(file: &str, host: &str) -> io::Result<()> {
    let known = std::fs::read_to_string(file)?;
    let left: String = known.lines().filter(|l| l.rsplit_once(' ').is_none_or(|(h, _)| h != host)).map(|l| format!("{l}\n")).collect();
    desktop::app::write_atomic(std::path::Path::new(file), left.as_bytes())
}

/// Signing in with a password never needs to ask a third computer.
struct NoNetwork;
impl NetworkClient for NoNetwork {
    fn send(&self, _: &sspi::NetworkRequest) -> sspi::Result<Vec<u8>> { Err(sspi::Error::new(sspi::ErrorKind::NoAuthenticatingAuthority, "Kerberos is not supported")) }
}

#[expect(deprecated, reason = "every field has to be named, the old ones too")]
fn config(s: &Start) -> Config {
    let (domain, name) = split_user(&s.user);
    Config {
        credentials: Credentials::UsernamePassword { username: name.into(), password: s.password.clone() },
        domain: (!domain.is_empty()).then(|| domain.into()),
        enable_tls: true, enable_credssp: true, enable_standard_rdp_security: false,
        keyboard_type: gcc::KeyboardType::IBM_ENHANCED, keyboard_subtype: 0, keyboard_layout: 0x409, keyboard_functional_keys_count: 12,
        connection_type: gcc::ConnectionType::Lan, ime_file_name: String::new(), dig_product_id: String::new(),
        // Windows only accepts an even width.
        desktop_size: DesktopSize { width: s.w.clamp(640, 4096) & !1, height: s.h.clamp(480, 4096) },
        monitor_layout: None,
        bitmap: Some(ironrdp_connector::BitmapConfig { lossy_compression: true, color_depth: 32, codecs: capability_sets::client_codecs_capabilities(&[]).unwrap_or_default(), drawing_orders: false }),
        client_build: 0, client_name: "AZZROS".into(), client_dir: "C:\\Windows\\System32\\mstscax.dll".into(), platform: capability_sets::MajorPlatformType::UNIX,
        // The desktop draws its own pointer.
        enable_server_pointer: false, pointer_software_rendering: false,
        request_data: None, autologon: !s.password.is_empty(), enable_audio_playback: false, enable_audio_capture: false, redirect_multiple_audio_devices: false, audio_playback_mode: None,
        compression_type: None, multitransport_flags: None, support_dyn_vc_gfx_protocol: false, rdp_version: gcc::RdpVersion::V5_PLUS,
        performance_flags: client_info::PerformanceFlags::default(), desktop_scale_factor: 0, desktop_physical_size: None, desktop_orientation: None, device_scale_factor: None, monitor_extended_layout: None,
        relative_mouse_input: false, hardware_id: None, license_cache: None, timezone_info: client_info::TimezoneInfo::default(), dynamic_time_zone: None,
        alternate_shell: String::new(), work_dir: String::new(), remote_application_mode: false, rail_support_level: capability_sets::RailSupportLevel::empty(),
    }
}

fn explain(e: ConnectorError) -> Failure {
    let mut text = e.to_string();
    let mut source = std::error::Error::source(&e);
    let mut hung_up = false;
    while let Some(s) = source {
        hung_up |= s.downcast_ref::<io::Error>().is_some_and(|e| matches!(e.kind(), io::ErrorKind::UnexpectedEof | io::ErrorKind::ConnectionReset));
        text += &format!(": {s}");
        source = s.source();
    }
    let why = match e.kind() {
        ConnectorErrorKind::Credssp(_) | ConnectorErrorKind::AccessDenied => Reason::Login,
        ConnectorErrorKind::Negotiation(_) => Reason::Unsupported,
        _ if hung_up => Reason::Ended,
        _ => Reason::Other,
    };
    Failure(why, text)
}

fn sign_in(s: &Start) -> Res<(ConnectionResult, Framed<Tls>)> {
    let tcp = connect(&s.host, 3389)?;
    let local = tcp.local_addr()?;
    let mut framed = Framed::new(tcp);
    let mut c = ClientConnector::new(config(s), local);
    let upgrade = ironrdp_blocking::connect_begin(&mut framed, &mut c).map_err(explain)?;
    let tcp = framed.into_inner_no_leftover();

    #[expect(deprecated, reason = "the other provider needs a C library that does not build for this system")]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let tls = rustls::ClientConfig::builder_with_provider(provider.clone()).with_safe_default_protocol_versions().map_err(|e| odd(e.to_string()))?
        .dangerous().with_custom_certificate_verifier(Arc::new(AnyCertificate(provider))).with_no_client_auth();
    let host = crate::resolve::split_port(&s.host, 3389).0;
    let name = ServerName::try_from(host.to_string()).or_else(|_| ServerName::try_from("windows")).map_err(|e| odd(e.to_string()))?;
    let mut tls = rustls::ClientConnection::new(Arc::new(tls), name).map_err(|e| odd(e.to_string()))?;
    let mut sock = Sock { s: tcp, patient: true };
    while tls.is_handshaking() { tls.complete_io(&mut sock).map_err(|e| Failure(Reason::Unsupported, format!("TLS: {e}")))?; }
    let cert = tls.peer_certificates().and_then(|c| c.first()).ok_or_else(|| odd("no certificate"))?.to_vec();
    // Before the password is used for anything.
    check_identity(&s.known_hosts, &s.host, &cert)?;
    let key = public_key(&cert).ok_or_else(|| odd("the certificate was not understood"))?.to_vec();

    let upgraded = ironrdp_blocking::mark_as_upgraded(upgrade, &mut c);
    let mut framed = Framed::new(rustls::StreamOwned::new(tls, sock));
    match ironrdp_blocking::connect_finalize(upgraded, c, &mut framed, &mut NoNetwork, host.to_string().into(), key, None).map_err(explain)? {
        ConnectionOutcome::Connected(r) => Ok((r, framed)),
        ConnectionOutcome::Redirected(_) => Err(Failure(Reason::Unsupported, "the server sends its visitors to another computer".into())),
    }
}

struct Session { stage: ActiveStage, image: DecodedImage, framed: Framed<Tls>, input: Database }
impl Session {
    fn show(&self, link: &mut Link, r: &ironrdp_pdu::geometry::InclusiveRectangle) -> io::Result<()> {
        let (right, bottom) = (r.right.min(self.image.width() - 1), r.bottom.min(self.image.height() - 1));
        if r.left > right || r.top > bottom { return Ok(()) }
        let (w, h) = (right - r.left + 1, bottom - r.top + 1);
        let mut px = Vec::with_capacity(w as usize * h as usize);
        for y in r.top..=bottom {
            let a = y as usize * self.image.stride() + r.left as usize * 4;
            px.extend(self.image.data()[a..a + w as usize * 4].chunks_exact(4).map(|c| 0xff000000 | u32::from_le_bytes([c[0], c[1], c[2], 0])));
        }
        link.tell(&Tell::Pixels { x: r.left, y: r.top, w, h, px })
    }
    fn type_in(&mut self, a: &Ask) -> Res<()> {
        let mut o: Vec<Operation> = vec![];
        match *a {
            Ask::Pointer { x, y, buttons } => {
                o.push(Operation::MouseMove(MousePosition { x: x.min(self.image.width() - 1), y: y.min(self.image.height() - 1) }));
                for (bit, b) in [(1, MouseButton::Left), (2, MouseButton::Middle), (4, MouseButton::Right)] {
                    let down = buttons & bit != 0;
                    if down != self.input.is_mouse_button_pressed(b) { o.push(if down { Operation::MouseButtonPressed(b) } else { Operation::MouseButtonReleased(b) }) }
                }
            }
            Ask::Wheel(d) => o.push(Operation::WheelRotations(WheelRotations { is_vertical: true, rotation_units: d as i16 * 120 })),
            Ask::Key { code, down } => if let Some((extended, c)) = keys::scan(code) { let k = Scancode::from_u8(extended, c); o.push(if down { Operation::KeyPressed(k) } else { Operation::KeyReleased(k) }) },
            Ask::Start(_) => {}
        }
        let events = self.input.apply(o);
        for out in self.stage.process_fastpath_input(&mut self.image, &events).map_err(|e| odd(e.to_string()))? {
            if let ActiveStageOutput::ResponseFrame(f) = out { self.framed.write_all(&f)? }
        }
        Ok(())
    }
    /// The server starts over, usually because the screen has a new size.
    fn restart(&mut self, link: &mut Link, r: &ironrdp_connector::connection_activation::ConnectionActivationFactory) -> Res<()> {
        self.framed.get_inner_mut().0.sock.patient = true;
        let mut seq = r.create();
        let mut buf = ironrdp_core::WriteBuf::new();
        loop {
            if let ConnectionActivationState::Finalized { desktop_size, share_id, enable_server_pointer, pointer_software_rendering, static_channel_chunk_size, .. } = seq.connection_activation_state() {
                self.stage.reactivate(r.io_channel_id(), r.user_channel_id(), share_id, enable_server_pointer, pointer_software_rendering, static_channel_chunk_size);
                self.image = DecodedImage::new(PixelFormat::BgrA32, desktop_size.width, desktop_size.height);
                link.tell(&Tell::Size(desktop_size.width, desktop_size.height))?;
                break;
            }
            step(&mut self.framed, &mut seq, &mut buf)?;
        }
        self.framed.get_inner_mut().0.sock.patient = false;
        Ok(())
    }
}
fn step(framed: &mut Framed<Tls>, seq: &mut dyn Sequence, buf: &mut ironrdp_core::WriteBuf) -> Res<()> {
    buf.clear();
    let written = match seq.next_pdu_hint() {
        Some(h) => { let pdu = framed.read_by_hint(h)?; seq.step(&pdu, None, buf) }
        None => seq.step_no_input(buf),
    }.map_err(explain)?;
    if let Some(n) = written.size() { framed.write_all(&buf[..n])? }
    Ok(())
}

pub fn run(link: &mut Link, start: &Start) -> Res<()> {
    let (r, framed) = sign_in(start)?;
    let DesktopSize { width, height } = r.desktop_size;
    link.tell(&Tell::Size(width, height))?;
    let factory = r.activation_factory;
    let stage = ActiveStageBuilder {
        static_channels: r.static_channels, user_channel_id: r.user_channel_id, io_channel_id: r.io_channel_id, message_channel_id: r.message_channel_id, share_id: r.share_id,
        compression_type: r.compression_type, enable_server_pointer: r.enable_server_pointer, pointer_software_rendering: r.pointer_software_rendering,
    }.build();
    let mut s = Session { stage, image: DecodedImage::new(PixelFormat::BgrA32, width, height), framed, input: Database::new() };
    s.framed.get_inner_mut().0.sock.patient = false;
    let sync = ironrdp_input::synchronize_event(false, true, false, false);
    for out in s.stage.process_fastpath_input(&mut s.image, &[sync]).map_err(|e| odd(e.to_string()))? { if let ActiveStageOutput::ResponseFrame(f) = out { s.framed.write_all(&f)? } }
    loop {
        // The desktop hanging up is the normal end.
        let Ok(asked) = link.asked() else { return Ok(()) };
        for a in &asked { s.type_in(a)? }
        let mut idle = false;
        // A stream of pictures must not keep the keyboard waiting.
        for _ in 0..32 {
            let (action, frame) = match s.framed.read_pdu() {
                Ok(f) => f,
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => { idle = true; break }
                Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Err(Failure(Reason::Ended, String::new())),
                Err(e) => return Err(e.into()),
            };
            let at = s.framed.last_read_at();
            for out in s.stage.process(&mut s.image, action, &frame, at).map_err(|e| odd(e.to_string()))? {
                match out {
                    ActiveStageOutput::ResponseFrame(f) => s.framed.write_all(&f)?,
                    ActiveStageOutput::GraphicsUpdate(r) => s.show(link, &r)?,
                    ActiveStageOutput::DeactivateAll => s.restart(link, &factory)?,
                    ActiveStageOutput::Terminate(why) => return Err(Failure(Reason::Ended, why.description())),
                    _ => {}
                }
            }
        }
        if idle { wait([s.framed.get_inner().0.sock.s.as_raw_fd(), link.fd()], -1) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn identities_are_remembered() {
        let f = std::env::temp_dir().join(format!("azzros-known-{}", std::process::id()));
        let f = f.to_str().unwrap();
        let _ = std::fs::remove_file(f);
        assert!(check_identity(f, "pc", b"one").is_ok() && check_identity(f, "other", b"two").is_ok());
        assert!(check_identity(f, "pc", b"one").is_ok());
        assert!(matches!(check_identity(f, "pc", b"two"), Err(Failure(Reason::NewIdentity, _))));
        forget_identity(f, "pc").unwrap();
        assert!(check_identity(f, "pc", b"two").is_ok() && check_identity(f, "other", b"two").is_ok());
        std::fs::remove_file(f).unwrap();
    }
    #[test]
    fn broken_certificates_do_no_harm() {
        for b in [&b""[..], b"\x30", b"\x30\x84\xff\xff\xff\xff", b"\x30\x03\x30\x01\xa0", b"\x30\x80"] { assert_eq!(public_key(b), None) }
    }
}
