//@ #![dialect(Rust)]
//! 512-byte sectors. Root entries 0..28 point to data, 28 and 29 to index blocks.

/// Compute inode area, data bitmap and usable data sectors from the volume size.
//@ #[total]
pub fn geometry(total: u64, bitmap: u64) -> (u64, u64, u64)
//@ requires input { 0 < bitmap × 1 + bitmap * 1025 < total × total ≤ 0xffff_ffff }
//@ ensures partition { 1 + bitmap + result.0 + result.1 + result.2 ≡ total }
//@ ensures slots { result.0 * 4 ≡ bitmap * 4096 }
//@ ensures fits { result.2 ≤ result.1 * 4096 × 0 < result.1 }
//@ ensures minimal { result.1 * 4097 < total - (1 + bitmap * 1025) + 4097 }
{
    let inodes = bitmap * 1024;
    let available = total - 1 - bitmap - inodes;
    let maps = (available + 4096) / 4097;
    (inodes, maps, available - maps)
}

/// Physical inode sector and byte offset, reversible even on the last slot.
//@ #[total]
pub fn position(start: u64, inode: u64) -> (u64, u64)
//@ requires input { start ≤ 0xffff_ffff × inode ≤ 0xffff_ffff }
//@ ensures aligned { result.1 % 128 ≡ 0 × result.1 < 512 }
//@ ensures exact { start ≤ result.0 × 4 * (result.0 - start) + result.1 / 128 ≡ inode }
{
    (start + inode / 4, (inode % 4) * 128)
}

//@ #[total]
pub fn identify(start: u64, block: u64, byte: u64) -> u64
//@ requires input { start ≤ block × block ≤ 0xffff_ffff × byte < 512 × byte % 128 ≡ 0 }
//@ ensures inverse { start + result / 4 ≡ block × (result % 4) * 128 ≡ byte }
{
    (block - start) * 4 + byte / 128
}

/// Number of content blocks in a file, including its final partial block.
//@ #[total]
pub fn sectors(size: u64) -> u64
//@ requires file { size ≤ 8468480 }
//@ ensures minimum { size ≤ result * 512 × result * 512 < size + 512 × result ≤ 16540 }
{
    (size + 511) / 512
}

/// Physical blocks including the single root, double root and double children.
//@ #[total]
pub fn physical(count: u64) -> u64
//@ requires file { count ≤ 16540 }
//@ ensures exact { result ≡ specs.storage.physical count × result ≤ 16670 }
{
    if count <= 28 {
        count
    } else if count <= 156 {
        count + 1
    } else {
        count + 2 + (count - 156 + 127) / 128
    }
}

/// The path of a logical data block. Its allocation rank includes all
/// preceding index blocks, including those needed for this very data block.
//@ #[total]
pub fn leaf(index: u64) -> (u8, u64, u64)
//@ requires file { index < 16540 }
//@ ensures bounds { specs.storage.Legal result }
//@ ensures path { result ≡ specs.storage.leaf index }
//@ ensures position { specs.storage.rank result + 1 ≡ specs.storage.physical (index + 1) }
{
    if index < 28 {
        (0, 0, index)
    } else if index < 156 {
        (1, 0, index - 28)
    } else {
        let offset = index - 156;
        (3, offset / 128, offset % 128)
    }
}

/// Walk allocation order. Rank 28 names the single root, 157 the double
/// root; each later group of 129 starts with one index followed by 128 leaves.
//@ #[total]
pub fn slot(rank: u64) -> (u8, u64, u64)
//@ requires inside { rank < 16670 }
//@ ensures bounds { specs.storage.Legal result }
//@ ensures address { specs.storage.rank result ≡ rank }
{
    if rank < 29 {
        (0, 0, rank)
    } else if rank < 157 {
        (1, 0, rank - 29)
    } else if rank == 157 {
        (0, 0, 29)
    } else {
        let pos = rank - 158;
        let col = pos % 129;
        if col == 0 {
            (2, 0, pos / 129)
        } else {
            (3, pos / 129, col - 1)
        }
    }
}

/// Translate only valid bitmap positions to absolute disk sectors.
//@ #[total]
pub fn sector(first: u64, count: u64, index: u64) -> (bool, u64)
//@ requires disk { first + count ≤ 0xffff_ffff }
//@ ensures valid { (result.0 ≡ true) ↔ (index < count) }
//@ ensures address { result.0 ≡ true → result.1 ≡ first + index × first ≤ result.1 × result.1 < first + count }
//@ ensures rejected { result.0 ≡ false → result.1 ≡ 0 }
{
    if index >= count {
        (false, 0)
    } else {
        (true, first + index)
    }
}

/// Reverse the translation before giving a data sector back to the bitmap.
//@ #[total]
pub fn relative(first: u64, count: u64, block: u64) -> (bool, u64)
//@ requires disk { first + count ≤ 0xffff_ffff }
//@ ensures valid { (result.0 ≡ true) ↔ (first ≤ block × block < first + count) }
//@ ensures inverse { result.0 ≡ true → result.1 < count × first + result.1 ≡ block }
//@ ensures rejected { result.0 ≡ false → result.1 ≡ 0 }
{
    if block < first || block >= first + count {
        (false, 0)
    } else {
        (true, block - first)
    }
}
