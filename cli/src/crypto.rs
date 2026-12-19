use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use hkdf::Hkdf;
use rand::RngCore;
use sha2::Sha256;
use x25519_dalek::{PublicKey, StaticSecret};

pub struct Identity {
    pub signing: SigningKey,
    pub verify_pub: [u8; 32],
    pub box_secret: StaticSecret,
    pub box_pub: [u8; 32],
}

impl Identity {
    pub fn generate() -> Self {
        let mut seed = [0u8; 32];
        rand::thread_rng().fill_bytes(&mut seed);
        let signing = SigningKey::from_bytes(&seed);
        let verify_pub = signing.verifying_key().to_bytes();
        let mut box_bytes = [0u8; 32];
        rand::thread_rng().fill_bytes(&mut box_bytes);
        let box_secret = StaticSecret::from(box_bytes);
        let box_pub = *PublicKey::from(&box_secret).as_bytes();
        Self { signing, verify_pub, box_secret, box_pub }
    }

    pub fn from_config(ed_b64: &str, x_b64: &str) -> Result<Self, String> {
        let ed = STANDARD.decode(ed_b64).map_err(|_| "身份私钥格式无效".to_string())?;
        let x = STANDARD.decode(x_b64).map_err(|_| "加密私钥格式无效".to_string())?;
        let ed_arr: [u8; 32] = ed.try_into().map_err(|_| "身份私钥长度无效".to_string())?;
        let x_arr: [u8; 32] = x.try_into().map_err(|_| "加密私钥长度无效".to_string())?;
        let signing = SigningKey::from_bytes(&ed_arr);
        let verify_pub = signing.verifying_key().to_bytes();
        let box_secret = StaticSecret::from(x_arr);
        let box_pub = *PublicKey::from(&box_secret).as_bytes();
        Ok(Self { signing, verify_pub, box_secret, box_pub })
    }

    pub fn ed_b64(&self) -> String {
        STANDARD.encode(self.signing.to_bytes())
    }
    pub fn x_b64(&self) -> String {
        STANDARD.encode(self.box_secret.to_bytes())
    }
    pub fn verify_b64(&self) -> String {
        STANDARD.encode(self.verify_pub)
    }
    pub fn box_pub_b64(&self) -> String {
        STANDARD.encode(self.box_pub)
    }

    pub fn sign_b64(&self, message: &[u8]) -> String {
        let sig: Signature = self.signing.sign(message);
        STANDARD.encode(sig.to_bytes())
    }
}

pub fn verify_b64(pubkey_b64: &str, message: &[u8], sig_b64: &str) -> bool {
    let Ok(pk) = STANDARD.decode(pubkey_b64) else { return false; };
    let Ok(sig) = STANDARD.decode(sig_b64) else { return false; };
    let Ok(pk_arr) = <[u8; 32]>::try_from(pk) else { return false; };
    let Ok(sig_arr) = <[u8; 64]>::try_from(sig) else { return false; };
    let Ok(vk) = VerifyingKey::from_bytes(&pk_arr) else { return false; };
    vk.verify(message, &Signature::from_bytes(&sig_arr)).is_ok()
}

pub fn derive_ws_key(box_secret: &StaticSecret, server_pub: &[u8; 32], session_id: &str) -> [u8; 32] {
    let shared = box_secret.diffie_hellman(&PublicKey::from(*server_pub));
    let hk = Hkdf::<Sha256>::new(Some(session_id.as_bytes()), shared.as_bytes());
    let mut okm = [0u8; 32];
    hk.expand(b"agentlink-ws-v1", &mut okm).expect("hkdf");
    okm
}

