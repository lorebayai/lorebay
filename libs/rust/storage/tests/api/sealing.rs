use std::fs;
use std::sync::Arc;

use bytes::Bytes;
use lorebay_storage::Settings as StorageSettings;
use lorebay_storage::{
    FRAME_LEN, Location, ObjectHeader, ObjectKind, PART_LEN, PartBounds, Root, Scope, ScopeChain,
    ScopeKey, ScopeKeys, ScopeKind, SealedPart, StorageError, open, open_range, seal, seal_part,
    sealed_len, write,
};
use uuid::Uuid;

use super::helpers::{
    KeyDatabase, Stores, TestClock, bytes_of, chain, chunks, read_all, version_scopes,
};

#[tokio::test]
async fn sealed_bytes_do_not_open_without_the_key() {
    let fixture = KeyDatabase::new().await;
    let keys = ScopeKeys::new(
        fixture.runtime.clone(),
        fixture.provider(),
        Arc::new(TestClock::new()),
        &StorageSettings::default(),
    );
    let scopes = version_scopes();
    let chain = chain(&scopes);
    let key = keys.for_write(&chain).await.unwrap();
    let root = Root::new("lorebay").unwrap();
    let location = Location::new(&root, &scopes[0], ObjectKind::Versions, Uuid::now_v7()).unwrap();
    assert!(
        location
            .as_str()
            .starts_with(&format!("lorebay/tenants/{}/versions/", scopes[0].id))
    );
    let plain = bytes_of(FRAME_LEN * 3 + 137);
    let sealed = read_all(seal(&key, &location, chunks(plain.clone(), 777)))
        .await
        .unwrap();
    assert_eq!(sealed.len() as u64, sealed_len(plain.len() as u64));
    assert!(!sealed.windows(256).any(|window| window == &plain[..256]));
    let read_key = keys.for_read(&chain).await.unwrap();
    assert_eq!(
        read_all(open(
            &read_key,
            &location,
            sealed.len() as u64,
            chunks(sealed.clone(), 1_103)
        ))
        .await
        .unwrap(),
        plain
    );
    assert_ranges(&key, &location, &plain, &sealed).await;
    let mut sibling = scopes.clone();
    sibling[3].id = Uuid::now_v7();
    let wrong = keys
        .for_write(&ScopeChain::new(sibling).unwrap())
        .await
        .unwrap();
    assert_refused(&wrong, &location, &sealed).await;
    let relocated = Location::ext("ext/host/object").unwrap();
    assert_refused(&read_key, &relocated, &sealed).await;
    assert_tampering(&key, &location, &sealed).await;
    assert_boundaries(&key, &relocated).await;
    assert_account_photo(&keys, &root).await;
    assert_checked_locations_and_chains(&scopes);
    fixture.close().await;
}

#[tokio::test]
async fn stored_bytes_unreadable_without_key() {
    let fixture = KeyDatabase::new().await;
    let stores = Stores::new("lorebay").await;
    let keys = ScopeKeys::new(
        fixture.runtime.clone(),
        fixture.provider(),
        Arc::new(TestClock::new()),
        &StorageSettings::default(),
    );
    let scopes = version_scopes();
    let key = keys.for_write(&chain(&scopes)).await.unwrap();
    let mut sibling = scopes.clone();
    sibling[3].id = Uuid::now_v7();
    let wrong = keys.for_write(&chain(&sibling)).await.unwrap();
    for (kind, store) in stores.both() {
        for size in [FRAME_LEN * 2 + 1, PART_LEN + FRAME_LEN] {
            let location = Location::new(
                &Root::new("lorebay").unwrap(),
                &scopes[0],
                ObjectKind::Versions,
                Uuid::now_v7(),
            )
            .unwrap();
            let plain = bytes_of(size);
            let written = write(
                store.clone(),
                location.as_str(),
                seal(&key, &location, chunks(plain.clone(), 8192)),
            )
            .await
            .unwrap();
            let sealed = if kind == "local" {
                fs::read(stores.directory.path().join(location.as_str())).unwrap()
            } else {
                read_all(store.read(location.as_str(), None, written).await.unwrap())
                    .await
                    .unwrap()
            };
            assert_eq!(sealed.len() as u64, written);
            assert_eq!(written, sealed_len(size as u64));
            assert!(!sealed.windows(256).any(|window| window == &plain[..256]));
            assert_refused(&wrong, &location, &sealed).await;
            assert_eq!(
                read_all(open(&key, &location, written, chunks(sealed, 4096)))
                    .await
                    .unwrap(),
                plain
            );
        }
    }
    assert_eq!(
        fs::read_dir(stores.directory.path().join("lorebay/.writes"))
            .unwrap()
            .count(),
        0
    );
    fixture.close().await;
}

async fn assert_refused(key: &ScopeKey, location: &Location, sealed: &[u8]) {
    assert!(
        read_all(open(
            key,
            location,
            sealed.len() as u64,
            chunks(sealed.to_vec(), 8192)
        ))
        .await
        .is_err()
    );
}

async fn assert_boundaries(key: &ScopeKey, relocated: &Location) {
    for len in [0, 1, FRAME_LEN - 1, FRAME_LEN, FRAME_LEN + 1, FRAME_LEN * 2] {
        let bytes = bytes_of(len);
        let ciphertext = read_all(seal(key, relocated, chunks(bytes.clone(), 512)))
            .await
            .unwrap();
        assert_eq!(ciphertext.len() as u64, sealed_len(len as u64));
        assert_eq!(
            read_all(open(
                key,
                relocated,
                ciphertext.len() as u64,
                chunks(ciphertext, 701)
            ))
            .await
            .unwrap(),
            bytes
        );
    }
}

async fn assert_account_photo(keys: &ScopeKeys, root: &Root) {
    let account = Scope {
        kind: ScopeKind::Account,
        id: Uuid::now_v7(),
    };
    let account_key = keys
        .for_write(&ScopeChain::new(vec![account]).unwrap())
        .await
        .unwrap();
    let photo = Location::new(root, &account, ObjectKind::Photos, Uuid::now_v7()).unwrap();
    let ciphertext = read_all(seal(&account_key, &photo, chunks(vec![1, 2, 3], 1)))
        .await
        .unwrap();
    assert_eq!(
        read_all(open(
            &account_key,
            &photo,
            ciphertext.len() as u64,
            chunks(ciphertext, 10)
        ))
        .await
        .unwrap(),
        [1, 2, 3]
    );
}

async fn assert_ranges(key: &ScopeKey, location: &Location, plain: &[u8], sealed: &[u8]) {
    let length = sealed.len() as u64;
    for range in [
        0..0,
        0..1,
        0..plain.len() as u64,
        FRAME_LEN as u64 - 17..FRAME_LEN as u64 + 53,
        FRAME_LEN as u64..2 * FRAME_LEN as u64,
        plain.len() as u64 - 1..plain.len() as u64,
    ] {
        let request = open_range(key, location, length, range.clone()).unwrap();
        assert_eq!(request.header, 0..37);
        if range == (0..1) {
            assert_eq!(request.frames, 37..65_589);
        }
        if range == (FRAME_LEN as u64 - 17..FRAME_LEN as u64 + 53) {
            assert_eq!(request.frames, 37..131_141);
        }
        assert_eq!(request.take, range.end - range.start);
        let header = Bytes::copy_from_slice(
            &sealed[request.header.start as usize..request.header.end as usize],
        );
        let frames = sealed[request.frames.start as usize..request.frames.end as usize].to_vec();
        assert_eq!(
            read_all(request.open(header, chunks(frames, 307)))
                .await
                .unwrap(),
            plain[range.start as usize..range.end as usize]
        );
    }
    assert!(matches!(
        open_range(key, location, length, 0..plain.len() as u64 + 1),
        Err(StorageError::InvalidRange { .. })
    ));
    let start = 2;
    assert!(matches!(
        open_range(key, location, length, start..1),
        Err(StorageError::InvalidRange { .. })
    ));
    let request = open_range(key, location, length, 0..1).unwrap();
    assert!(
        read_all(request.open(Bytes::new(), chunks(Vec::new(), 1)))
            .await
            .is_err()
    );
}

async fn assert_tampering(key: &ScopeKey, location: &Location, sealed: &[u8]) {
    let header = open_range(key, location, sealed.len() as u64, 0..1)
        .unwrap()
        .header
        .end as usize;
    let frame = FRAME_LEN + 16;
    let mut moved = sealed.to_vec();
    moved[header..header + 2 * frame].rotate_left(frame);
    let mut dropped = sealed.to_vec();
    dropped.drain(header..header + frame);
    let mut flipped = sealed.to_vec();
    flipped[header + 1] ^= 1;
    let mut trailing = sealed.to_vec();
    trailing.push(0);
    for bytes in [
        sealed[..sealed.len() - 1].to_vec(),
        sealed[..header].to_vec(),
        sealed[..header + 3 * frame].to_vec(),
        moved,
        dropped,
        flipped,
        trailing,
    ] {
        assert!(matches!(
            read_all(open(key, location, bytes.len() as u64, chunks(bytes, 4096))).await,
            Err(StorageError::Corrupt)
        ));
    }
    assert!(
        read_all(open(
            key,
            location,
            sealed.len() as u64,
            chunks(sealed[..sealed.len() - 1].to_vec(), 4096)
        ))
        .await
        .is_err()
    );
    assert!(
        read_all(open(
            key,
            location,
            sealed.len() as u64 - 1,
            chunks(sealed.to_vec(), 4096)
        ))
        .await
        .is_err()
    );
}

fn assert_checked_locations_and_chains(scopes: &[Scope]) {
    for path in ["ext/", "ext/a//b", "ext/a/../b", "ext/a/./b", "lorebay/a"] {
        assert!(Location::ext(path).is_err());
    }
    for root in ["ext", "ext/nested", "", "a/../b"] {
        assert!(Root::new(root).is_err());
    }
    assert!(ScopeChain::new(vec![]).is_err());
    assert!(ScopeChain::new(scopes[1..].to_vec()).is_err());
    assert!(ScopeChain::new(vec![scopes[0], scopes[3]]).is_err());
    let root = Root::new("lorebay").unwrap();
    let account = Scope {
        kind: ScopeKind::Account,
        id: Uuid::now_v7(),
    };
    for kind in [
        ObjectKind::Exports,
        ObjectKind::Renditions,
        ObjectKind::Texts,
        ObjectKind::Versions,
    ] {
        assert!(matches!(
            Location::new(&root, &account, kind, Uuid::now_v7()),
            Err(StorageError::InvalidLocation(_))
        ));
    }
    assert!(matches!(
        Location::new(&root, &scopes[0], ObjectKind::Photos, Uuid::now_v7()),
        Err(StorageError::InvalidLocation(_))
    ));
}

#[tokio::test]
async fn seal_part_opens_split_object() {
    let fixture = KeyDatabase::new().await;
    let keys = ScopeKeys::new(
        fixture.runtime.clone(),
        fixture.provider(),
        Arc::new(TestClock::new()),
        &StorageSettings::default(),
    );
    let key = keys.for_write(&chain(&version_scopes())).await.unwrap();
    let location = Location::ext("ext/parts/version").unwrap();
    let header = ObjectHeader::new().unwrap();
    let sizes = [5 * 1024 * 1024, 5 * 1024 * 1024 + FRAME_LEN, 100];
    let plain = bytes_of(sizes.iter().sum());
    let sealed = sealed_pieces(&key, &location, &header, &plain, sizes).await;
    assert_eq!(
        read_all(open(
            &key,
            &location,
            sealed.len() as u64,
            chunks(sealed.clone(), 8192)
        ))
        .await
        .unwrap(),
        plain
    );
    assert_ranges(&key, &location, &plain, &sealed).await;
    assert_part_ranges(
        &key,
        &location,
        &plain,
        &sealed,
        [sizes[0], sizes[0] + sizes[1]],
    )
    .await;
    assert_part_boundaries(&key, &location, &header).await;
    let wrong = seal_piece(
        &key,
        &location,
        &header,
        (sizes[0], sizes[0] + sizes[1]),
        plain[sizes[0]..sizes[0] + sizes[1]].to_vec(),
    )
    .await
    .unwrap();
    let mut tampered = sealed;
    let start = 37 + sizes[0] + sizes[0] / FRAME_LEN * 16;
    tampered[start..start + wrong.bytes.len()].copy_from_slice(&wrong.bytes);
    assert_refused(&key, &location, &tampered).await;
    fixture.close().await;
}

async fn seal_piece(
    key: &ScopeKey,
    location: &Location,
    header: &ObjectHeader,
    bounds: (usize, usize),
    bytes: Vec<u8>,
) -> Result<SealedPart, StorageError> {
    seal_part(
        key,
        location,
        header,
        PartBounds {
            offset: bounds.0 as u64,
            object_len: bounds.1 as u64,
        },
        chunks(bytes, 8192),
    )
    .await
}

async fn assert_part_boundaries(key: &ScopeKey, location: &Location, header: &ObjectHeader) {
    for (offset, end, size) in [
        (0, FRAME_LEN * 2, 1),
        (1, FRAME_LEN * 2, FRAME_LEN),
        (0, FRAME_LEN, FRAME_LEN + 1),
    ] {
        assert!(matches!(
            seal_piece(key, location, header, (offset, end), vec![1; size]).await,
            Err(StorageError::InvalidRange { .. })
        ));
    }
    let empty = seal_piece(key, location, header, (0, 0), Vec::new())
        .await
        .unwrap();
    assert_eq!(empty.bytes.len(), 53);
    assert!(
        read_all(open(key, location, 53, chunks(empty.bytes.to_vec(), 10)))
            .await
            .unwrap()
            .is_empty()
    );
    let bytes = bytes_of(2 * FRAME_LEN);
    let whole = seal_piece(key, location, header, (0, bytes.len()), bytes.clone())
        .await
        .unwrap();
    let first = seal_piece(
        key,
        location,
        header,
        (0, bytes.len()),
        bytes[..FRAME_LEN].to_vec(),
    )
    .await
    .unwrap();
    let last = seal_piece(
        key,
        location,
        header,
        (FRAME_LEN, bytes.len()),
        bytes[FRAME_LEN..].to_vec(),
    )
    .await
    .unwrap();
    let split = [first.bytes.as_ref(), last.bytes.as_ref()].concat();
    assert_eq!(whole.bytes.as_ref(), split);
    assert_eq!(split.len() as u64, sealed_len(bytes.len() as u64));
    assert_eq!(
        read_all(open(key, location, split.len() as u64, chunks(split, 77)))
            .await
            .unwrap(),
        bytes
    );
}

async fn assert_part_ranges(
    key: &ScopeKey,
    location: &Location,
    plain: &[u8],
    sealed: &[u8],
    boundaries: [usize; 2],
) {
    for boundary in boundaries {
        let range = open_range(
            key,
            location,
            sealed.len() as u64,
            boundary as u64 - 10..boundary as u64 + 10,
        )
        .unwrap();
        let frames = sealed[range.frames.start as usize..range.frames.end as usize].to_vec();
        assert_eq!(
            read_all(range.open(Bytes::copy_from_slice(&sealed[..37]), chunks(frames, 31)))
                .await
                .unwrap(),
            plain[boundary - 10..boundary + 10]
        );
    }
}

async fn sealed_pieces(
    key: &ScopeKey,
    location: &Location,
    header: &ObjectHeader,
    plain: &[u8],
    sizes: [usize; 3],
) -> Vec<u8> {
    let mut sealed = Vec::new();
    let mut offset = 0;
    for size in sizes {
        let bytes = plain[offset..offset + size].to_vec();
        let part = seal_piece(key, location, header, (offset, plain.len()), bytes.clone())
            .await
            .unwrap();
        let again = seal_piece(key, location, header, (offset, plain.len()), bytes)
            .await
            .unwrap();
        assert_eq!(part.bytes, again.bytes);
        assert_eq!(part.fingerprint, again.fingerprint);
        let changed = seal_piece(key, location, header, (offset, plain.len()), vec![7; size])
            .await
            .unwrap();
        assert_ne!(part.fingerprint, changed.fingerprint);
        sealed.extend_from_slice(&part.bytes);
        offset += size;
    }
    sealed
}
