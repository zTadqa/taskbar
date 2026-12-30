//! Pictures that stay for long and are rarely painted, as small as Windows makes them within microseconds.
use windows::Win32::Storage::Compression::*;

/// `None` when that gains nothing.
pub fn pack(px: &[u8]) -> Option<Box<[u8]>> {
    let (mut h, mut out, mut n) = (COMPRESSOR_HANDLE::default(), vec![0; px.len()], 0);
    unsafe {
        CreateCompressor(COMPRESS_ALGORITHM_XPRESS, None, &mut h).ok()?;
        let done = Compress(h, Some(px.as_ptr() as _), px.len(), Some(out.as_mut_ptr() as _), out.len(), &mut n);
        let _ = CloseCompressor(h);
        done.ok()?;
    }
    out.truncate(n);
    Some(out.into())
}
/// The `n` bytes that were packed.
pub fn unpack(packed: &[u8], n: usize) -> Vec<u8> {
    unpack_checked(packed, n).unwrap_or_else(|| vec![0; n])
}

/// Cache files may be incomplete. Only draw a fully decoded band.
pub fn unpack_checked(packed: &[u8], n: usize) -> Option<Vec<u8>> {
    let (mut h, mut out, mut size) = (DECOMPRESSOR_HANDLE::default(), vec![0; n], 0);
    unsafe {
        CreateDecompressor(COMPRESS_ALGORITHM_XPRESS, None, &mut h).ok()?;
        let done = Decompress(h, Some(packed.as_ptr() as _), packed.len(), Some(out.as_mut_ptr() as _), n, Some(&mut size));
        let _ = CloseDecompressor(h);
        done.ok()?;
    }
    (size == n).then_some(out)
}

#[test]
fn what_was_packed_comes_back() {
    let icon: Vec<u8> = (0..64 * 64 * 4u32).map(|i| if i % 256 < 128 { (i / 256) as u8 } else { 0 }).collect();
    let small = pack(&icon).unwrap();
    assert!(small.len() < icon.len() / 3);
    assert!(unpack(&small, icon.len()) == icon);
    // Noise does not get smaller, and neither does nothing.
    let mut x = 1u32;
    let noise: Vec<u8> = (0..4096).map(|_| ((x = x.wrapping_mul(1664525).wrapping_add(1013904223)), x >> 24).1 as u8).collect();
    assert!(pack(&noise).is_none() && pack(&[]).is_none());
}
