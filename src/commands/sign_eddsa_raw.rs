use crate::apdu::Instruction;
use crate::error::LedgerError;
use crate::protocol;
use crate::transport::Transport;
use crate::types::{Bip32Path, Signature};

use super::sign_tx::parse_signature;

/// Sign `message` directly with pure Ed25519 (RFC 8032) — no Blake2b, no intent
/// prefix. The signature verifies with any standard Ed25519 verifier, which is
/// what W3C Verifiable Credential proofs (VC-JWS, Data Integrity) require.
///
/// Params: (1) `[len: u32 LE][message]`, (2) BIP32 path (must be an identity path).
/// Returns a 64-byte Ed25519 signature.
pub fn exec(
    transport: &dyn Transport,
    message: &[u8],
    path: &Bip32Path,
) -> Result<Signature, LedgerError> {
    if !path.is_identity() {
        return Err(LedgerError::InvalidPath(
            "raw EdDSA signing requires an identity path (use Bip32Path::identity)".into(),
        ));
    }

    let mut param1 = Vec::with_capacity(4 + message.len());
    param1.extend_from_slice(&(message.len() as u32).to_le_bytes());
    param1.extend_from_slice(message);

    let param2 = path.serialize();

    let result = protocol::execute(transport, Instruction::SignEddsaRaw, &[param1, param2])?;
    parse_signature(&result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apdu::{ApduAnswer, ApduCommand};
    use crate::error::TransportError;

    struct PanicTransport;
    impl Transport for PanicTransport {
        fn exchange(&self, _cmd: &ApduCommand) -> Result<ApduAnswer, TransportError> {
            panic!("transport must not be used when the path guard rejects");
        }
    }

    #[test]
    fn rejects_non_identity_path() {
        let msg = [0u8; 64];
        let err = exec(&PanicTransport, &msg, &Bip32Path::iota(0, 0, 0)).unwrap_err();
        assert!(matches!(err, LedgerError::InvalidPath(_)));
        let err = exec(&PanicTransport, &msg, &Bip32Path::testnet(0, 0, 0)).unwrap_err();
        assert!(matches!(err, LedgerError::InvalidPath(_)));
    }
}
