//! Object data encoding for clear signing.
//!
//! For non-standard token transfers, the host provides object data so the
//! device can show coin details instead of falling back to blind signing.

use byteorder::{LittleEndian, WriteBytesExt};

/// An object the device can display, in the encoding the chain hashes.
///
/// The device looks objects up by digest, so the bytes have to match the chain exactly.
#[derive(Debug, Clone)]
pub struct ObjectData(Vec<u8>);

/// Type of a coin without type parameters. Convert an SDK object for the others.
#[derive(Debug, Clone)]
pub struct TypeTag {
    pub address: [u8; 32],
    pub module: String,
    pub name: String,
}

#[derive(Debug, Clone)]
pub enum Owner {
    AddressOwner([u8; 32]),
    ObjectOwner([u8; 32]),
    Shared { initial_shared_version: u64 },
    Immutable,
}

impl ObjectData {
    /// A coin of IOTA itself.
    pub fn gas_coin(
        version: u64,
        contents: Vec<u8>,
        owner: Owner,
        previous_transaction: [u8; 33],
        storage_rebate: u64,
    ) -> Self {
        Self::encode(
            &[1],
            version,
            &contents,
            &owner,
            &previous_transaction,
            storage_rebate,
        )
    }

    /// A coin of any other token; IOTA has its own encoding, see [`Self::gas_coin`].
    pub fn coin(
        type_tag: TypeTag,
        version: u64,
        contents: Vec<u8>,
        owner: Owner,
        previous_transaction: [u8; 33],
        storage_rebate: u64,
    ) -> Self {
        let mut object_type = vec![3];
        encode_type_tag(&mut object_type, &type_tag);
        Self::encode(
            &object_type,
            version,
            &contents,
            &owner,
            &previous_transaction,
            storage_rebate,
        )
    }

    pub fn staked_iota(
        version: u64,
        contents: Vec<u8>,
        owner: Owner,
        previous_transaction: [u8; 33],
        storage_rebate: u64,
    ) -> Self {
        Self::encode(
            &[2],
            version,
            &contents,
            &owner,
            &previous_transaction,
            storage_rebate,
        )
    }

    fn encode(
        object_type: &[u8],
        version: u64,
        contents: &[u8],
        owner: &Owner,
        previous_transaction: &[u8; 33],
        storage_rebate: u64,
    ) -> Self {
        let mut buf = vec![0x00]; // ObjectData::Move
        buf.extend_from_slice(object_type);
        buf.write_u64::<LittleEndian>(version).unwrap();

        // BCS Vec<u8>: ULEB128 length prefix
        write_uleb128(&mut buf, contents.len() as u64);
        buf.extend_from_slice(contents);

        match owner {
            Owner::AddressOwner(addr) => {
                buf.push(0);
                buf.extend_from_slice(addr);
            }
            Owner::ObjectOwner(addr) => {
                buf.push(1);
                buf.extend_from_slice(addr);
            }
            Owner::Shared {
                initial_shared_version,
            } => {
                buf.push(2);
                buf.write_u64::<LittleEndian>(*initial_shared_version)
                    .unwrap();
            }
            Owner::Immutable => {
                buf.push(3);
            }
        }

        buf.extend_from_slice(previous_transaction);
        buf.write_u64::<LittleEndian>(storage_rebate).unwrap();

        Self(buf)
    }
}

fn encode_type_tag(buf: &mut Vec<u8>, tag: &TypeTag) {
    buf.push(7); // TypeTag::Struct
    buf.extend_from_slice(&tag.address);
    write_bcs_string(buf, &tag.module);
    write_bcs_string(buf, &tag.name);
    write_uleb128(buf, 0); // no type_params
}

fn write_bcs_string(buf: &mut Vec<u8>, s: &str) {
    write_uleb128(buf, s.len() as u64);
    buf.extend_from_slice(s.as_bytes());
}

fn write_uleb128(buf: &mut Vec<u8>, mut val: u64) {
    loop {
        let mut byte = (val & 0x7F) as u8;
        val >>= 7;
        if val != 0 {
            byte |= 0x80;
        }
        buf.push(byte);
        if val == 0 {
            break;
        }
    }
}

/// Wire format for SignTx parameter 3:
/// `[count: u32 LE][obj_len: u32 LE][obj_data]...`
pub fn encode_objects(objects: &[ObjectData]) -> Vec<u8> {
    let mut buf = Vec::new();
    buf.write_u32::<LittleEndian>(objects.len() as u32).unwrap();

    for obj in objects {
        buf.write_u32::<LittleEndian>(obj.0.len() as u32).unwrap();
        buf.extend_from_slice(&obj.0);
    }

    buf
}

#[cfg(feature = "iota-sdk-types")]
impl TryFrom<iota_sdk_types::Object> for ObjectData {
    type Error = String;

    /// Fails for anything but coins and StakedIota, which the device can't display.
    fn try_from(obj: iota_sdk_types::Object) -> Result<Self, Self::Error> {
        let displayable = obj.as_opt_struct().is_some_and(|s| {
            let tag = s.struct_tag();
            tag.opt_coin_type().is_some() || is_staked_iota(tag)
        });
        if !displayable {
            return Err(
                "unsupported object type for clear signing (expected coin or staked IOTA)".into(),
            );
        }
        Ok(Self(obj.to_bcs()))
    }
}

#[cfg(feature = "iota-sdk-types")]
fn is_staked_iota(tag: &iota_sdk_types::StructTag) -> bool {
    tag.address() == iota_sdk_types::Address::SYSTEM
        && tag.module().as_str() == "staking_pool"
        && tag.name().as_str() == "StakedIota"
        && tag.type_params().is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Sample {
        digest: &'static str,
        bcs: &'static str,
    }

    // Objects and digests as returned by the testnet GraphQL endpoint.
    const GAS_COIN: Sample = Sample {
        digest: "4e94feb2fd3648944527af22bc1a5ee2cab7c7b8c97d50630e1c802c0cc65b41",
        bcs: "00018a1cd30f0000000028036807e0c4de3febf57df6fd8f4bc1ef28874e12cfaedd115d7c82eb50e1572f00e1f505000000000000000000000000000000000000000000000000000000000000000000000000002039a34eb541b20579ce13a05192ff2a9ade0bb1d18e45ccaeb576ebe7f860eb03b0f50e0000000000",
    };
    const TOKEN_COIN: Sample = Sample {
        digest: "a46702f8193209e853abe67fb1404c02215d8a0436ef4ff5530aba29da4fd7ee",
        bcs: "00030733e3f3f7eceac19e9360202f019015c72d30fa228a621af37960f66bb1008d09057573647430055553445430000dde5e2e00000000287d3e12dd07f765b1d682ba35b0e47853189bd13e6a6a48a69e745df0c2e4774d703c773b0000000000000000000000000000000000000000000000000000000000000000000000000020c7d7f05938b7832e36d6078a558604c44f0ac9ec37534104571711722e228c5c504b140000000000",
    };
    #[cfg(feature = "iota-sdk-types")]
    const LP_COIN: Sample = Sample {
        digest: "c5afd910ff235e770946917a52badbcfea95a0741ec294519ec8856e3858bb2d",
        bcs: "0003073682b38ab5cb9300eae416f70e5f57c67b8b1f0a047a4f85a5218ddc2e27aeb804706f6f6c024c50020742f4a92a7a3993b977b8356dcee107731bd34f7bb2165ac60465ae1958b3d4d105736d6f6b6505534d4f4b450007000000000000000000000000000000000000000000000000000000000000000204696f746104494f5441006335f7340000000028ad7fdf76dace4a655d1d6b9bbc80e709508d387c56da2ae00fd25ec7deef9a11a20d3167c357000000000000000000000000000000000000000000000000000000000000000000000020b745b00aa132c45e76ca482d71ecad7ed8537f5362452415f5380ba6d48135ef70441e0000000000",
    };
    const STAKED_IOTA: Sample = Sample {
        digest: "172f98dd66a9621a9ecb5ea4fab083c7fc56b7f4e6a94a9577c956eb2d6e1e92",
        bcs: "0002cbf5ae250000000050000122ccbf0660aecd9efd4acfd5d3a2d07687eb085b0de8a34297c0b5f1e846f3bc1ff26a35ad349789cae7e686e5c5937e525aa25def018cd3e89e3c70b2068901000000000000e034716a0000000000fef690341cef56025dd1602770da62cf43f3cac83509a7748b3a4a28b89e61b7202cc43d50192959cfc3e5242b92771c1c533a31feeb6792f6c88bbda4998902de3099130000000000",
    };

    fn assert_digest(object: &ObjectData, sample: &Sample) {
        use blake2::{digest::consts::U32, Blake2b, Digest};
        let mut hasher = <Blake2b<U32> as Digest>::new();
        hasher.update(b"Object::");
        hasher.update(&object.0);
        assert_eq!(hex::encode(hasher.finalize()), sample.digest);
    }

    struct Parts {
        version: u64,
        contents: Vec<u8>,
        previous_transaction: [u8; 33],
        storage_rebate: u64,
    }

    /// Splits an address-owned sample whose type takes `type_len` bytes.
    fn parts(sample: &Sample, type_len: usize, contents_len: usize) -> (Parts, Owner) {
        let bytes = hex::decode(sample.bcs).unwrap();
        let (version, rest) = bytes[1 + type_len..].split_at(8);
        assert_eq!(rest[0] as usize, contents_len);
        let (contents, rest) = rest[1..].split_at(contents_len);
        assert_eq!(rest[0], 0);
        let (owner, rest) = rest[1..].split_at(32);
        let (previous_transaction, storage_rebate) = rest.split_at(33);
        (
            Parts {
                version: u64::from_le_bytes(version.try_into().unwrap()),
                contents: contents.to_vec(),
                previous_transaction: previous_transaction.try_into().unwrap(),
                storage_rebate: u64::from_le_bytes(storage_rebate.try_into().unwrap()),
            },
            Owner::AddressOwner(owner.try_into().unwrap()),
        )
    }

    #[test]
    fn built_objects_hash_to_the_chain_digest() {
        let (p, owner) = parts(&GAS_COIN, 1, 40);
        assert_digest(
            &ObjectData::gas_coin(
                p.version,
                p.contents,
                owner,
                p.previous_transaction,
                p.storage_rebate,
            ),
            &GAS_COIN,
        );

        let (p, owner) = parts(&STAKED_IOTA, 1, 80);
        assert_digest(
            &ObjectData::staked_iota(
                p.version,
                p.contents,
                owner,
                p.previous_transaction,
                p.storage_rebate,
            ),
            &STAKED_IOTA,
        );

        let type_tag = TypeTag {
            address: hex::decode(
                "33e3f3f7eceac19e9360202f019015c72d30fa228a621af37960f66bb1008d09",
            )
            .unwrap()
            .try_into()
            .unwrap(),
            module: "usdt0".into(),
            name: "USDT0".into(),
        };
        let (p, owner) = parts(&TOKEN_COIN, 1 + 1 + 32 + 6 + 6 + 1, 40);
        assert_digest(
            &ObjectData::coin(
                type_tag,
                p.version,
                p.contents,
                owner,
                p.previous_transaction,
                p.storage_rebate,
            ),
            &TOKEN_COIN,
        );
    }

    #[cfg(feature = "iota-sdk-types")]
    #[test]
    fn converted_sdk_objects_hash_to_the_chain_digest() {
        for sample in [&GAS_COIN, &TOKEN_COIN, &LP_COIN, &STAKED_IOTA] {
            let object =
                iota_sdk_types::Object::from_bcs(&hex::decode(sample.bcs).unwrap()).unwrap();
            assert_digest(&ObjectData::try_from(object).unwrap(), sample);
        }
    }

    #[test]
    fn encode_objects_format() {
        let obj = ObjectData::gas_coin(1, vec![0u8; 40], Owner::Immutable, [0u8; 33], 0);
        let buf = encode_objects(&[obj]);

        assert_eq!(&buf[0..4], &[1, 0, 0, 0]); // count=1 LE
        let obj_len = u32::from_le_bytes([buf[4], buf[5], buf[6], buf[7]]) as usize;
        assert_eq!(buf.len(), 4 + 4 + obj_len);
    }

    #[test]
    fn uleb128_encoding() {
        let mut buf = Vec::new();
        write_uleb128(&mut buf, 0);
        assert_eq!(buf, vec![0]);

        buf.clear();
        write_uleb128(&mut buf, 127);
        assert_eq!(buf, vec![127]);

        buf.clear();
        write_uleb128(&mut buf, 128);
        assert_eq!(buf, vec![0x80, 0x01]);

        buf.clear();
        write_uleb128(&mut buf, 300);
        assert_eq!(buf, vec![0xAC, 0x02]);
    }
}
