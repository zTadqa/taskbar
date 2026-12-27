//! Explorer stores GUIDs in Windows byte order. Old per-desktop keys outlive their desktops.
pub fn id(bytes: &[u8]) -> Option<u128> {
    let mut a: [u8; 16] = bytes.try_into().ok()?;
    a[..4].reverse();
    a[4..6].reverse();
    a[6..8].reverse();
    let value = u128::from_be_bytes(a);
    (value != 0).then_some(value)
}

pub fn order(bytes: &[u8]) -> Vec<u128> {
    let mut ids = vec![];
    for value in bytes.as_chunks::<16>().0.iter().filter_map(|b| id(b)) {
        if !ids.contains(&value) {
            ids.push(value);
        }
    }
    ids
}

#[test]
fn only_whole_nonzero_distinct_guids_in_explorer_order() {
    let a = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16];
    let b = [25; 16];
    let data = [&a[..], &[0; 16], &b, &a, &b[..15]].concat();
    assert_eq!(order(&data), [0x0403020106050807090a0b0c0d0e0f10, u128::from_be_bytes(b)]);
    assert_eq!(id(&data), None);
    assert!(order(&[0; 47]).is_empty() && order(&[99; 15]).is_empty());
}
