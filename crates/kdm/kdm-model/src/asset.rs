//! References to assets the host keeps (the kit asset standard; Kit UI protocol section 7k,
//! `asset.put` and `asset.get`): the text of a LUT imported into the project is named
//! `kition-asset:<sha256>` in the KDM state, never held in it. The bytes are the host's (the
//! workspace's `.kition/objects/` on the person's machine, the object store on Kition One); the
//! editor reads the ones the project needs through the host and hands them to the engine, which
//! keeps them by hash for this session (the session's blob store), and a change carries
//! references, not bytes. A `Lut` stores the shared reference form (`kition_kit::kdm::asset::AssetRef`,
//! `KitModel` M30). The `.kfilm` file holds no bytes; a package carries them for a program without
//! the host's store (`crate::file::save_package`).

pub use kition_kit::kdm::asset::{ASSET_REF_PREFIX, AssetRef, asset_hash_of, asset_ref, is_asset_hash};

#[cfg(test)]
mod tests {
    use super::*;

    const HASH: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    #[test]
    fn references_name_a_lower_case_sha256() {
        assert_eq!(asset_hash_of(&asset_ref(HASH)), Some(HASH));
        assert_eq!(asset_hash_of("kition-asset:abc"), None);
        assert_eq!(asset_hash_of(&format!("kition-asset:{}", HASH.to_uppercase())), None);
        assert_eq!(asset_hash_of(HASH), None, "a bare hash is not a reference");
    }
}
