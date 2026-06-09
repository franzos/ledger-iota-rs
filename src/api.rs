//! High-level API - [`LedgerIota`] wraps a transport connection and
//! exposes all supported operations.

use crate::commands;
use crate::error::LedgerError;
use crate::objects::{self, ObjectData};
use crate::transport::{self, Transport, TransportType};
use crate::types::{AppVersion, Bip32Path};

#[cfg(not(feature = "iota-sdk-types"))]
use crate::types::{Address, PublicKey, Signature};

#[cfg(feature = "iota-sdk-types")]
type PublicKey = iota_sdk_types::Ed25519PublicKey;
#[cfg(feature = "iota-sdk-types")]
type Address = iota_sdk_types::Address;
#[cfg(feature = "iota-sdk-types")]
type Signature = iota_sdk_types::Ed25519Signature;

const MIN_VERSION: (u8, u8, u8) = (0, 9, 0);

/// First app version that supports the `SignEddsaRaw` instruction.
const RAW_SIGN_MIN_VERSION: (u8, u8, u8) = (1, 1, 0);

/// Current state of the Ledger device from the wallet's perspective.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeviceStatus {
    /// IOTA app is open and ready.
    Connected,
    /// Device is locked — user needs to enter the PIN.
    Locked,
    /// Device is on the dashboard — no app is open.
    AppClosed,
    /// A different app is open on the device.
    WrongApp(String),
    /// No Ledger device found on USB (unplugged or PIN screen at boot).
    Disconnected,
}

fn is_iota_app(name: &str) -> bool {
    name.to_ascii_lowercase().contains("iota")
}

/// High-level interface to the IOTA Ledger app.
///
/// Wraps a transport connection (USB HID or TCP) and exposes
/// all supported operations: key derivation, address verification,
/// transaction signing.
pub struct LedgerIota {
    transport: Box<dyn Transport>,
}

impl LedgerIota {
    /// Connect to a Ledger device and verify the IOTA app is open.
    pub fn new(transport_type: &TransportType) -> Result<Self, LedgerError> {
        let transport = transport::open(transport_type)?;
        let ledger = Self { transport };

        let version = ledger.get_version()?;
        if !is_iota_app(&version.name) {
            return Err(LedgerError::WrongApp(version.name));
        }
        if !version_ok(&version) {
            return Err(LedgerError::InvalidResponse(format!(
                "app {version} is too old - update to at least {}.{}.{}",
                MIN_VERSION.0, MIN_VERSION.1, MIN_VERSION.2,
            )));
        }

        Ok(ledger)
    }

    /// Useful for testing or injecting a custom transport.
    pub fn with_transport(transport: Box<dyn Transport>) -> Self {
        Self { transport }
    }

    /// Query the app version and name from the device.
    pub fn get_version(&self) -> Result<AppVersion, LedgerError> {
        commands::get_version::exec(self.transport.as_ref())
    }

    /// Derive the public key and address for the given BIP32 path.
    // `.into()` converts to the iota-sdk-types under that feature; a no-op otherwise.
    #[allow(clippy::useless_conversion)]
    pub fn get_pubkey(&self, path: &Bip32Path) -> Result<(PublicKey, Address), LedgerError> {
        let (pk, addr) = commands::get_pubkey::exec(self.transport.as_ref(), path)?;
        Ok((pk.into(), addr.into()))
    }

    /// Shows the address on device and waits for user confirmation.
    #[allow(clippy::useless_conversion)]
    pub fn verify_address(&self, path: &Bip32Path) -> Result<(PublicKey, Address), LedgerError> {
        let (pk, addr) = commands::verify_address::exec(self.transport.as_ref(), path)?;
        Ok((pk.into(), addr.into()))
    }

    /// Sign an arbitrary message.
    ///
    /// The device displays the message and asks for confirmation before signing.
    /// The signature covers `Blake2b-256([3, 0, 0] || message)`.
    ///
    /// Max message size: 2 KB on Nano X, 4 KB on other devices.
    pub fn sign_message(&self, message: &[u8], path: &Bip32Path) -> Result<Signature, LedgerError> {
        let mut intent_message = Vec::with_capacity(3 + message.len());
        intent_message.extend_from_slice(&[3, 0, 0]);
        intent_message.extend_from_slice(message);
        self.sign_tx(&intent_message, path, None)
    }

    /// Pass `objects` to enable clear signing for non-standard tokens.
    #[allow(clippy::useless_conversion)]
    pub fn sign_tx(
        &self,
        tx: &[u8],
        path: &Bip32Path,
        objects: Option<&[ObjectData]>,
    ) -> Result<Signature, LedgerError> {
        let encoded_objects = objects.map(objects::encode_objects);
        let sig = commands::sign_tx::exec(
            self.transport.as_ref(),
            tx,
            path,
            encoded_objects.as_deref(),
        )?;
        Ok(sig.into())
    }

    /// Sign `message` directly with pure Ed25519 (RFC 8032) — no Blake2b, no
    /// intent prefix. The result verifies with any standard Ed25519 verifier,
    /// which is what W3C Verifiable Credential proofs (VC-JWS, Data Integrity)
    /// require.
    ///
    /// Constraints:
    /// - `path` must be an identity path ([`Bip32Path::identity`]), disjoint from
    ///   funding paths so this key can never sign a transaction;
    /// - the "Raw EdDSA Signing" setting must be enabled on the device;
    /// - the device must run app version >= 1.1.0;
    /// - `message` length must be 64..=`MESSAGE_MAX_LENGTH` (2 KB Nano X, 4 KB others).
    #[allow(clippy::useless_conversion)]
    pub fn sign_eddsa_raw(
        &self,
        message: &[u8],
        path: &Bip32Path,
    ) -> Result<Signature, LedgerError> {
        let version = self.get_version()?;
        if (version.major, version.minor, version.patch) < RAW_SIGN_MIN_VERSION {
            return Err(LedgerError::UnsupportedByApp(format!(
                "raw EdDSA signing requires app >= {}.{}.{} — device has {version}",
                RAW_SIGN_MIN_VERSION.0, RAW_SIGN_MIN_VERSION.1, RAW_SIGN_MIN_VERSION.2,
            )));
        }
        let sig = commands::sign_eddsa_raw::exec(self.transport.as_ref(), message, path)?;
        Ok(sig.into())
    }

    /// Whether the connected app supports [`sign_eddsa_raw`](Self::sign_eddsa_raw)
    /// (app >= 1.1.0). Lets a caller branch before attempting to sign instead of
    /// catching [`LedgerError::UnsupportedByApp`].
    pub fn supports_eddsa_raw(&self) -> Result<bool, LedgerError> {
        let v = self.get_version()?;
        Ok((v.major, v.minor, v.patch) >= RAW_SIGN_MIN_VERSION)
    }

    /// Tell the IOTA app to quit (the device goes back to the dashboard).
    pub fn quit(&self) -> Result<(), LedgerError> {
        commands::quit::exec(self.transport.as_ref())
    }

    /// Check whether the IOTA app is currently open on the device.
    pub fn is_app_open(&self) -> bool {
        match self.get_version() {
            Ok(v) => is_iota_app(&v.name),
            Err(_) => false,
        }
    }

    /// Probe the device and return its current status.
    pub fn check_status(&self) -> DeviceStatus {
        match self.get_version() {
            Ok(v) if is_iota_app(&v.name) => DeviceStatus::Connected,
            Ok(v) => DeviceStatus::WrongApp(v.name),
            Err(LedgerError::DeviceLocked) => DeviceStatus::Locked,
            Err(LedgerError::AppNotOpen) => DeviceStatus::AppClosed,
            Err(LedgerError::WrongApp(name)) => DeviceStatus::WrongApp(name),
            Err(LedgerError::Transport(_)) => {
                #[cfg(feature = "hid")]
                if transport::hid::HidTransport::is_device_present() {
                    // Device is on USB but the stale handle can't talk to it.
                    // Try to reconnect and re-probe before assuming "locked".
                    if self.transport.reconnect().is_ok() {
                        return match self.get_version() {
                            Ok(v) if is_iota_app(&v.name) => DeviceStatus::Connected,
                            Ok(v) => DeviceStatus::WrongApp(v.name),
                            Err(LedgerError::DeviceLocked) => DeviceStatus::Locked,
                            Err(LedgerError::AppNotOpen) => DeviceStatus::AppClosed,
                            Err(LedgerError::WrongApp(name)) => DeviceStatus::WrongApp(name),
                            Err(_) => DeviceStatus::Locked,
                        };
                    }
                    return DeviceStatus::Locked;
                }
                DeviceStatus::Disconnected
            }
            Err(_) => DeviceStatus::Disconnected,
        }
    }

    /// Reconnect the underlying transport and verify the IOTA app is still open.
    pub fn reconnect(&self) -> Result<(), LedgerError> {
        self.transport.reconnect()?;
        let version = self.get_version()?;
        if !is_iota_app(&version.name) {
            return Err(LedgerError::WrongApp(version.name));
        }
        Ok(())
    }
}

fn version_ok(v: &AppVersion) -> bool {
    (v.major, v.minor, v.patch) >= MIN_VERSION
}

#[cfg(test)]
mod tests {
    use super::*;

    fn version(major: u8, minor: u8, patch: u8) -> AppVersion {
        AppVersion {
            major,
            minor,
            patch,
            name: "iota".into(),
        }
    }

    #[test]
    fn version_ok_exact_minimum() {
        assert!(version_ok(&version(0, 9, 0)));
    }

    #[test]
    fn version_ok_above_minimum() {
        assert!(version_ok(&version(0, 9, 1)));
        assert!(version_ok(&version(0, 10, 0)));
        assert!(version_ok(&version(1, 0, 0)));
    }

    #[test]
    fn version_ok_below_minimum() {
        assert!(!version_ok(&version(0, 8, 9)));
        assert!(!version_ok(&version(0, 8, 255)));
        assert!(!version_ok(&version(0, 0, 0)));
    }
}
