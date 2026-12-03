//! The phone remote's encryption (see `remote.rs`, `remote.html`, and Connect in
//! needle-mobile).
//!
//! The remote's address carries a 256-bit secret in its fragment:
//! `http://192.168.1.5:47380/r/<path>/#<secret>`. A browser never sends a fragment over the
//! network, so the secret stays on the phone and in the QR code. From it, HKDF-SHA-256 makes:
//! - `path`: the address's 128-bit id, which is not the secret and does not reveal it;
//! - one 256-bit key for what the phone sends, and one for what the computer answers.
//!
//! Every request is sealed with XChaCha20-Poly1305 (random 24-byte nonce). Every answer is a
//! stream of sealed frames bound to its request's nonce, each frame's number, and whether it is
//! the last, so an answer cannot be cut short, reordered, or given to another request. A
//! request also carries a session (made by `hello`, kept only while the remote runs) and a
//! counter, and the computer takes each counter once (a 64-wide window, for requests that
//! overtake each other), so a request recorded on the Wi-Fi cannot be played again.
//!
//! Only symmetric crypto: nothing here relies on a problem a quantum computer solves.
//!
//! What this does NOT do: the page itself (remote.html and its script) still comes over plain
//! http, because a phone's browser has no way to trust this computer's certificate. Someone
//! who can CHANGE traffic on the Wi-Fi (not just read it) could serve a page whose script
//! sends the secret elsewhere. Reading the traffic gives them nothing. Needle on a phone
//! (Connect) does not load the page, so it is safe from that too.
use anyhow::{Result, bail};
use base64::Engine;
use chacha20poly1305::{
    KeyInit, XChaCha20Poly1305, XNonce,
    aead::{Aead, Payload},
};
use std::{
    collections::VecDeque,
    io::{Read, Write},
    sync::Mutex,
};

const SALT: &[u8] = b"needle-remote/1";
const REQUEST_AD: &[u8] = b"needle-remote/1 request";
const ANSWER_AD: &[u8] = b"needle-remote/1 answer";
/// The most plain bytes in one answer frame.
pub const FRAME: usize = 64 * 1024;
const TAG: usize = 16;
const LAST: u32 = 1 << 31;
pub const NONCE: usize = 24;

fn b64() -> base64::engine::GeneralPurpose {
    base64::engine::general_purpose::URL_SAFE_NO_PAD
}

/// A new secret for the remote's address: 32 random bytes, in base64url (43 characters).
pub fn new_secret() -> String {
    use rand::RngCore;
    let mut secret = [0u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut secret);
    b64().encode(secret)
}

/// Whether `text` is a secret from [`new_secret`] (addresses from before 2.1.1 had a shorter
/// key in the path, and need a new address).
pub fn is_secret(text: &str) -> bool {
    b64().decode(text).is_ok_and(|bytes| bytes.len() == 32)
}

/// The keys made from one secret.
#[derive(Clone)]
pub struct Keys {
    /// The address's id: `/r/<path>/`.
    pub path: String,
    up: [u8; 32],
    down: [u8; 32],
}

impl Keys {
    pub fn from_secret(secret: &str) -> Option<Self> {
        let secret = b64().decode(secret.trim()).ok()?;
        if secret.len() != 32 {
            return None;
        }
        let hkdf = hkdf::Hkdf::<sha2::Sha256>::new(Some(SALT), &secret);
        let derive = |info: &[u8], out: &mut [u8]| hkdf.expand(info, out).ok();
        let (mut path, mut up, mut down) = ([0u8; 16], [0u8; 32], [0u8; 32]);
        derive(b"path", &mut path)?;
        derive(b"to computer", &mut up)?;
        derive(b"to phone", &mut down)?;
        Some(Self {
            path: b64().encode(path),
            up,
            down,
        })
    }
}

fn random_nonce() -> [u8; NONCE] {
    use rand::RngCore;
    let mut nonce = [0u8; NONCE];
    rand::rngs::OsRng.fill_bytes(&mut nonce);
    nonce
}

/// A request from the phone: its nonce, and the sealed body to send (`nonce || sealed`).
pub fn seal_request(keys: &Keys, plain: &[u8]) -> ([u8; NONCE], Vec<u8>) {
    let nonce = random_nonce();
    let cipher = XChaCha20Poly1305::new((&keys.up).into());
    let sealed = cipher
        .encrypt(
            XNonce::from_slice(&nonce),
            Payload {
                msg: plain,
                aad: REQUEST_AD,
            },
        )
        .expect("XChaCha20-Poly1305 seals any length we send");
    let mut body = nonce.to_vec();
    body.extend_from_slice(&sealed);
    (nonce, body)
}

/// A request on the computer: its nonce and its plain bytes, or `None` when it was not sealed
/// with this secret (or was changed on the way).
pub fn open_request(keys: &Keys, body: &[u8]) -> Option<([u8; NONCE], Vec<u8>)> {
    if body.len() < NONCE + TAG {
        return None;
    }
    let (nonce, sealed) = body.split_at(NONCE);
    let cipher = XChaCha20Poly1305::new((&keys.up).into());
    let plain = cipher
        .decrypt(
            XNonce::from_slice(nonce),
            Payload {
                msg: sealed,
                aad: REQUEST_AD,
            },
        )
        .ok()?;
    Some((nonce.try_into().ok()?, plain))
}

fn frame_nonce(base: &[u8; NONCE], index: u64) -> XNonce {
    let mut nonce = *base;
    for (byte, i) in nonce[16..].iter_mut().zip(index.to_be_bytes()) {
        *byte ^= i;
    }
    XNonce::clone_from_slice(&nonce)
}

fn frame_ad(request: &[u8; NONCE], index: u64, last: bool) -> Vec<u8> {
    let mut ad = ANSWER_AD.to_vec();
    ad.extend_from_slice(request);
    ad.extend_from_slice(&index.to_be_bytes());
    ad.push(u8::from(last));
    ad
}

/// The computer's answer, written as sealed frames: `base nonce`, then per frame a 4-byte
/// length (its top bit set on the last frame) and the sealed bytes. The plain stream is a
/// 4-byte length, the head (JSON), and the body.
pub struct AnswerWriter<W: Write> {
    out: W,
    cipher: XChaCha20Poly1305,
    base: [u8; NONCE],
    request: [u8; NONCE],
    index: u64,
    pending: Vec<u8>,
}

impl<W: Write> AnswerWriter<W> {
    /// Starts an answer to the request with `request` nonce, with its `head`.
    pub fn new(
        mut out: W,
        keys: &Keys,
        request: [u8; NONCE],
        head: &serde_json::Value,
    ) -> std::io::Result<Self> {
        let base = random_nonce();
        out.write_all(&base)?;
        let head = serde_json::to_vec(head)?;
        let mut pending = (head.len() as u32).to_be_bytes().to_vec();
        pending.extend_from_slice(&head);
        Ok(Self {
            out,
            cipher: XChaCha20Poly1305::new((&keys.down).into()),
            base,
            request,
            index: 0,
            pending,
        })
    }

    fn frame(&mut self, plain: &[u8], last: bool) -> std::io::Result<()> {
        let sealed = self
            .cipher
            .encrypt(
                &frame_nonce(&self.base, self.index),
                Payload {
                    msg: plain,
                    aad: &frame_ad(&self.request, self.index, last),
                },
            )
            .map_err(|_| std::io::Error::other("Could not seal the answer"))?;
        let mut length = sealed.len() as u32;
        if last {
            length |= LAST;
        }
        self.out.write_all(&length.to_be_bytes())?;
        self.out.write_all(&sealed)?;
        self.index += 1;
        Ok(())
    }

    /// The last frame; the answer is whole.
    pub fn finish(mut self) -> std::io::Result<W> {
        let rest = std::mem::take(&mut self.pending);
        self.frame(&rest, true)?;
        self.out.flush()?;
        Ok(self.out)
    }
}

impl<W: Write> Write for AnswerWriter<W> {
    fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
        self.pending.extend_from_slice(data);
        // Full frames go now; the rest waits, so the last frame can say it is the last.
        while self.pending.len() > FRAME {
            let rest = self.pending.split_off(FRAME);
            let full = std::mem::replace(&mut self.pending, rest);
            self.frame(&full, false)?;
        }
        Ok(data.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.out.flush()
    }
}

/// A whole answer in memory: `head` and `body`, sealed.
pub fn seal_answer(
    keys: &Keys,
    request: [u8; NONCE],
    head: &serde_json::Value,
    body: &[u8],
) -> Vec<u8> {
    let mut writer =
        AnswerWriter::new(Vec::new(), keys, request, head).expect("writing to memory");
    writer.write_all(body).expect("writing to memory");
    writer.finish().expect("writing to memory")
}

/// Reads a sealed answer as its plain stream. Any change, cut, or extra frame is an error,
/// never wrong bytes.
pub struct AnswerReader<R: Read> {
    inner: R,
    cipher: XChaCha20Poly1305,
    base: [u8; NONCE],
    request: [u8; NONCE],
    index: u64,
    plain: Vec<u8>,
    at: usize,
    finished: bool,
}

fn broken(why: &str) -> std::io::Error {
    std::io::Error::new(std::io::ErrorKind::InvalidData, why.to_string())
}

impl<R: Read> AnswerReader<R> {
    pub fn new(mut inner: R, keys: &Keys, request: [u8; NONCE]) -> std::io::Result<Self> {
        let mut base = [0u8; NONCE];
        inner.read_exact(&mut base)?;
        Ok(Self {
            inner,
            cipher: XChaCha20Poly1305::new((&keys.down).into()),
            base,
            request,
            index: 0,
            plain: vec![],
            at: 0,
            finished: false,
        })
    }

    fn next_frame(&mut self) -> std::io::Result<()> {
        let mut length = [0u8; 4];
        self.inner
            .read_exact(&mut length)
            .map_err(|_| broken("The answer was cut short"))?;
        let length = u32::from_be_bytes(length);
        let last = length & LAST != 0;
        let length = (length & !LAST) as usize;
        if length > FRAME + TAG {
            return Err(broken("The answer is not valid"));
        }
        let mut sealed = vec![0u8; length];
        self.inner
            .read_exact(&mut sealed)
            .map_err(|_| broken("The answer was cut short"))?;
        self.plain = self
            .cipher
            .decrypt(
                &frame_nonce(&self.base, self.index),
                Payload {
                    msg: &sealed,
                    aad: &frame_ad(&self.request, self.index, last),
                },
            )
            .map_err(|_| broken("The answer is not valid"))?;
        self.at = 0;
        self.index += 1;
        self.finished = last;
        Ok(())
    }

    /// The answer's head (JSON), read first.
    pub fn head(&mut self) -> std::io::Result<serde_json::Value> {
        let mut length = [0u8; 4];
        self.read_exact(&mut length)?;
        let length = u32::from_be_bytes(length) as usize;
        if length > FRAME {
            return Err(broken("The answer is not valid"));
        }
        let mut head = vec![0u8; length];
        self.read_exact(&mut head)?;
        serde_json::from_slice(&head).map_err(|_| broken("The answer is not valid"))
    }
}

impl<R: Read> Read for AnswerReader<R> {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        while self.at == self.plain.len() {
            if self.finished {
                return Ok(0);
            }
            self.next_frame()?;
        }
        let n = buffer.len().min(self.plain.len() - self.at);
        buffer[..n].copy_from_slice(&self.plain[self.at..self.at + n]);
        self.at += n;
        Ok(n)
    }
}

/// A whole answer: its head and body.
pub fn open_answer(
    keys: &Keys,
    request: [u8; NONCE],
    sealed: &[u8],
) -> std::io::Result<(serde_json::Value, Vec<u8>)> {
    let mut reader = AnswerReader::new(sealed, keys, request)?;
    let head = reader.head()?;
    let mut body = vec![];
    reader.read_to_end(&mut body)?;
    Ok((head, body))
}

/// The sessions the computer knows: each takes every counter once.
#[derive(Default)]
pub struct Sessions {
    list: Mutex<VecDeque<(String, Window)>>,
}

/// Why a request was refused.
#[derive(Debug, PartialEq, Eq)]
pub enum Refused {
    /// No such session (the remote started again, or it was the oldest of many): the phone
    /// says `hello` again.
    Unknown,
    /// This counter was used already: a request played again.
    Replayed,
}

const MAX_SESSIONS: usize = 32;
const WINDOW: u64 = 64;

#[derive(Default)]
struct Window {
    top: u64,
    seen: u64,
}

impl Window {
    fn take(&mut self, counter: u64) -> bool {
        if counter == 0 {
            return false;
        }
        if counter > self.top {
            let shift = counter - self.top;
            self.seen = if shift >= WINDOW { 0 } else { self.seen << shift };
            self.seen |= 1;
            self.top = counter;
            return true;
        }
        let back = self.top - counter;
        if back >= WINDOW || self.seen & (1 << back) != 0 {
            return false;
        }
        self.seen |= 1 << back;
        true
    }
}

impl Sessions {
    /// A new session, for a `hello`. The oldest goes when there are many.
    pub fn start(&self) -> String {
        let mut id = [0u8; 16];
        rand::RngCore::fill_bytes(&mut rand::rngs::OsRng, &mut id);
        let id = b64().encode(id);
        let mut list = self.list.lock().unwrap_or_else(|e| e.into_inner());
        if list.len() >= MAX_SESSIONS {
            list.pop_front();
        }
        list.push_back((id.clone(), Window::default()));
        id
    }

    /// Takes `counter` in `session`, once.
    pub fn take(&self, session: &str, counter: u64) -> Result<(), Refused> {
        let mut list = self.list.lock().unwrap_or_else(|e| e.into_inner());
        let window = list
            .iter_mut()
            .find(|(id, _)| id == session)
            .map(|(_, w)| w)
            .ok_or(Refused::Unknown)?;
        if window.take(counter) {
            Ok(())
        } else {
            Err(Refused::Replayed)
        }
    }
}

/// A remote address split into the part sent over the network and its secret:
/// `http://192.168.1.5:47380/r/<path>/#<secret>`.
pub fn split_address(link: &str) -> Result<(String, Keys)> {
    let link = link.trim();
    let Some((base, secret)) = link.split_once('#') else {
        bail!(
            "This address is from an older Needle, or not whole. Scan the QR code in your computer's Settings again."
        );
    };
    let keys = Keys::from_secret(secret).ok_or_else(|| {
        anyhow::anyhow!(
            "This address is not whole. Scan the QR code in your computer's Settings again."
        )
    })?;
    let mut base = base.to_string();
    if !base.ends_with('/') {
        base.push('/');
    }
    if !base.ends_with(&format!("/r/{}/", keys.path)) {
        bail!("This address does not fit its key. Scan the QR code in your computer's Settings again.");
    }
    Ok((base, keys))
}

/// Talks to a remote: Needle on a phone (Connect), and the tests.
pub struct Client {
    base: String,
    keys: Keys,
    http: reqwest::blocking::Client,
    /// For songs and covers: no limit on the whole answer (a long song over slow Wi-Fi).
    stream_http: reqwest::blocking::Client,
    /// The session from `hello`, and the last counter used in it.
    session: Mutex<Option<(String, u64)>>,
}

impl Client {
    /// For the remote at `link` (its address with the secret after the `#`): `http` for
    /// questions, `stream_http` for songs and covers ([`Client::ask_stream`]).
    pub fn new(
        link: &str,
        http: reqwest::blocking::Client,
        stream_http: reqwest::blocking::Client,
    ) -> Result<Self> {
        let (base, keys) = split_address(link)?;
        Ok(Self {
            base,
            keys,
            http,
            stream_http,
            session: Mutex::new(None),
        })
    }

    /// The address without its secret: `http://192.168.1.5:47380/r/<path>/`.
    pub fn base(&self) -> &str {
        &self.base
    }

    fn post(
        &self,
        ask: &serde_json::Value,
        stream: bool,
    ) -> Result<(u16, [u8; NONCE], reqwest::blocking::Response)> {
        let (nonce, body) = seal_request(&self.keys, &serde_json::to_vec(ask)?);
        let http = if stream { &self.stream_http } else { &self.http };
        let response = http
            .post(format!("{}x", self.base))
            .header("Content-Type", "application/octet-stream")
            .body(body)
            .send()
            .map_err(|e| anyhow::anyhow!("{}", e.without_url()))?;
        Ok((response.status().as_u16(), nonce, response))
    }

    fn next(&self) -> Result<(String, u64)> {
        let mut session = self.session.lock().unwrap_or_else(|e| e.into_inner());
        if session.is_none() {
            let (status, nonce, response) =
                self.post(&serde_json::json!({ "op": "hello" }), false)?;
            if status != 200 {
                bail!(refusal(status));
            }
            let mut reader = AnswerReader::new(response, &self.keys, nonce)?;
            reader.head()?;
            let answer: serde_json::Value = serde_json::from_reader(reader)?;
            let id = answer["session"]
                .as_str()
                .ok_or_else(|| anyhow::anyhow!("Needle on your computer did not answer as expected"))?;
            *session = Some((id.to_string(), 0));
        }
        let (id, counter) = session.as_mut().expect("set above");
        *counter += 1;
        Ok((id.clone(), *counter))
    }

    /// Asks the remote (`ask` has an "op"); the answer's head, and its body to read.
    pub fn ask(
        &self,
        ask: serde_json::Value,
    ) -> Result<(serde_json::Value, AnswerReader<reqwest::blocking::Response>)> {
        self.asked(ask, false)
    }

    /// [`Client::ask`] for a song or a cover, read as it comes, with no limit on its time.
    pub fn ask_stream(
        &self,
        ask: serde_json::Value,
    ) -> Result<(serde_json::Value, AnswerReader<reqwest::blocking::Response>)> {
        self.asked(ask, true)
    }

    fn asked(
        &self,
        ask: serde_json::Value,
        stream: bool,
    ) -> Result<(serde_json::Value, AnswerReader<reqwest::blocking::Response>)> {
        for attempt in 0..2 {
            let (session, counter) = self.next()?;
            let mut ask = ask.clone();
            ask["s"] = session.into();
            ask["c"] = counter.into();
            let (status, nonce, response) = self.post(&ask, stream)?;
            match status {
                200 => {
                    let mut reader = AnswerReader::new(response, &self.keys, nonce)?;
                    let head = reader.head()?;
                    return Ok((head, reader));
                }
                // The remote started again since: a new session, and once more.
                410 if attempt == 0 => {
                    *self.session.lock().unwrap_or_else(|e| e.into_inner()) = None;
                }
                status => bail!(refusal(status)),
            }
        }
        bail!(refusal(410))
    }

    /// Asks, and reads the answer as JSON: its status and body.
    pub fn json(&self, ask: serde_json::Value) -> Result<(u16, serde_json::Value)> {
        let (head, reader) = self.ask(ask)?;
        let status = head["status"].as_u64().unwrap_or(0) as u16;
        let body = serde_json::from_reader(reader).unwrap_or_default();
        Ok((status, body))
    }
}

fn refusal(status: u16) -> String {
    match status {
        404 => "Needle on your computer does not know this address. Scan the QR code in its Settings again.".into(),
        status => format!("Needle on your computer answered {status}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn requests_and_answers_open_only_with_their_keys() {
        let secret = new_secret();
        assert_eq!(secret.len(), 43);
        assert!(is_secret(&secret));
        assert!(!is_secret("abcdefghijklmnop1234"));
        let keys = Keys::from_secret(&secret).unwrap();
        assert_eq!(keys.path.len(), 22);
        assert!(!secret.contains(&keys.path));
        let other = Keys::from_secret(&new_secret()).unwrap();
        let (nonce, body) = seal_request(&keys, b"{\"op\":\"state\"}");
        let (opened, plain) = open_request(&keys, &body).unwrap();
        assert_eq!((opened, plain.as_slice()), (nonce, &b"{\"op\":\"state\"}"[..]));
        assert!(open_request(&other, &body).is_none());
        let mut changed = body.clone();
        changed[30] ^= 1;
        assert!(open_request(&keys, &changed).is_none());
        // An answer meant for the phone cannot pass as a request (one key each way).
        let answer = seal_answer(&keys, nonce, &json!({"status": 200}), b"hello");
        assert!(open_request(&keys, &answer).is_none());
        let (head, body) = open_answer(&keys, nonce, &answer).unwrap();
        assert_eq!((head["status"].as_i64(), body.as_slice()), (Some(200), &b"hello"[..]));
        // Given to another request, it does not open.
        let (other_nonce, _) = seal_request(&keys, b"{}");
        assert!(open_answer(&keys, other_nonce, &answer).is_err());
        assert!(open_answer(&other, nonce, &answer).is_err());
    }

    #[test]
    fn a_long_answer_cannot_be_cut_or_reordered() {
        let keys = Keys::from_secret(&new_secret()).unwrap();
        let (nonce, _) = seal_request(&keys, b"{}");
        let body: Vec<u8> = (0..FRAME * 3 + 123).map(|i| (i % 251) as u8).collect();
        let sealed = seal_answer(&keys, nonce, &json!({"status": 200}), &body);
        let (_, opened) = open_answer(&keys, nonce, &sealed).unwrap();
        assert_eq!(opened, body);
        // Cut after a whole frame: the reader notices the missing last frame.
        let first = 4 + (u32::from_be_bytes(sealed[NONCE..NONCE + 4].try_into().unwrap())
            & !LAST) as usize;
        assert!(open_answer(&keys, nonce, &sealed[..NONCE + first]).is_err());
        // A frame's "last" flag turned on: it no longer opens.
        let mut flagged = sealed.clone();
        flagged[NONCE] |= 0x80;
        assert!(open_answer(&keys, nonce, &flagged).is_err());
        // Two frames swapped.
        let second_at = NONCE + first;
        let second = 4 + (u32::from_be_bytes(sealed[second_at..second_at + 4].try_into().unwrap())
            & !LAST) as usize;
        let mut swapped = sealed[..NONCE].to_vec();
        swapped.extend_from_slice(&sealed[second_at..second_at + second]);
        swapped.extend_from_slice(&sealed[NONCE..second_at]);
        swapped.extend_from_slice(&sealed[second_at + second..]);
        assert!(open_answer(&keys, nonce, &swapped).is_err());
        // An empty body still has its head.
        let empty = seal_answer(&keys, nonce, &json!({"status": 404}), b"");
        assert_eq!(open_answer(&keys, nonce, &empty).unwrap().1.len(), 0);
    }

    #[test]
    fn each_counter_is_taken_once() {
        let sessions = Sessions::default();
        let id = sessions.start();
        assert_eq!(sessions.take("nope", 1), Err(Refused::Unknown));
        assert_eq!(sessions.take(&id, 0), Err(Refused::Replayed));
        assert_eq!(sessions.take(&id, 1), Ok(()));
        assert_eq!(sessions.take(&id, 1), Err(Refused::Replayed));
        // Requests that overtake each other still count, once each.
        assert_eq!(sessions.take(&id, 5), Ok(()));
        assert_eq!(sessions.take(&id, 3), Ok(()));
        assert_eq!(sessions.take(&id, 3), Err(Refused::Replayed));
        assert_eq!(sessions.take(&id, 200), Ok(()));
        // Too old for the window: refused rather than risk a replay.
        assert_eq!(sessions.take(&id, 100), Err(Refused::Replayed));
        // Many sessions: the oldest goes.
        for _ in 0..MAX_SESSIONS {
            sessions.start();
        }
        assert_eq!(sessions.take(&id, 201), Err(Refused::Unknown));
    }

    #[test]
    fn addresses_carry_their_secret_after_the_hash() {
        let secret = new_secret();
        let keys = Keys::from_secret(&secret).unwrap();
        let link = format!("http://192.168.1.5:47380/r/{}/#{secret}", keys.path);
        let (base, found) = split_address(&link).unwrap();
        assert_eq!(base, format!("http://192.168.1.5:47380/r/{}/", keys.path));
        assert_eq!(found.path, keys.path);
        assert!(split_address("http://192.168.1.5:47380/r/abcdefghijklmnopqrstuvwx/").is_err());
        let wrong = format!("http://192.168.1.5:47380/r/somethingelse/#{secret}");
        assert!(split_address(&wrong).is_err());
    }

    /// The same keys as the page's script makes: these values came from the page's own HKDF
    /// (noble-hashes, in remote_noble.js) for the secret 00 01 02 … 1f.
    #[test]
    fn the_keys_match_the_page() {
        let keys = Keys::from_secret("AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8").unwrap();
        let hex = |b: &[u8]| b.iter().map(|x| format!("{x:02x}")).collect::<String>();
        assert_eq!(keys.path, "T6zOMKTeRqHEM5UIu0uUhg");
        assert_eq!(
            hex(&keys.up),
            "0e197521451a23bb2508c3ac5281839e6903bf99b026d607859a1591be5020e6"
        );
        assert_eq!(
            hex(&keys.down),
            "0510cb6dab80ec4d0180107c347362472bba271fc6c286bc89d8845202e9a785"
        );
    }
}
