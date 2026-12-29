## [0.3.0] - 2026-12-29

### Changed
- `iota-sdk-types` 1.2, requires Rust 1.90
- `ObjectData` is opaque; `MoveObject` and `MoveObjectType` are gone

### Fixed
- Objects are encoded as on chain, so tokens and unstaking show their details on the device

## [0.2.0] - 2026-06-09

### Added
- `sign_eddsa_raw` — standard Ed25519 signing for W3C Verifiable Credentials (no Blake2b), on a disjoint identity path.
- `supports_eddsa_raw` — probe app support; older apps return a clear `UnsupportedByApp` error.

## [0.1.3] - 2026-02-14

### Fixed
- Attempt to recover from stale hid handle

## [0.1.2] - 2026-02-14

### Fixed
- Handling of different device states and reconnect

## [0.1.1] - 2026-02-14

### Added
- Message signing (`sign_message`)

## [0.1.0] - 2026-02-13

### Added
- Initial release
