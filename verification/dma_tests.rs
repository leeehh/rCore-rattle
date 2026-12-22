use crate::kernel::dma;

#[test]
fn reserve_boundary() {
    assert_eq!(dma::reserve(10, 16, 5), (true, 15));
    assert_eq!(dma::reserve(10, 16, 6), (false, 10));
    assert_eq!(dma::reserve(16, 16, 0), (false, 16));
    assert_eq!(dma::reserve(17, 16, 1), (false, 17));
    assert_eq!(dma::reserve(1, 16, u64::MAX), (false, 1));
}

#[test]
fn consecutive_frames() {
    for pages in [1, 2, 3, 16, 1000] {
        let (ok, next) = dma::reserve(0x80200, 0x88000, pages);
        assert!(ok);
        let base = dma::descending(next, pages, pages - 1);
        assert_eq!(dma::physical(base), 0x8020_0000);
        for i in 0..pages {
            let ppn = dma::descending(next, pages, pages - 1 - i);
            assert_eq!(ppn, dma::release_page(base, i));
            assert_eq!(dma::physical(ppn), 0x8020_0000 + i * 4096);
        }
    }
}
