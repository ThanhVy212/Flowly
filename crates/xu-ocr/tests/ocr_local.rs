//! Smoke test against the private receipt images.
//!
//! The images live in `packs/vn/tests/real/ocr_bill/`, which is gitignored, so
//! this test skips on a clean checkout. It only asserts aggregate coverage:
//! OCR quality depends on the installed Windows language pack, and some bills
//! are cropped or use fonts that lose the total.

use std::path::PathBuf;

#[test]
fn real_receipts_extract_dates_and_totals() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("packs")
        .join("vn")
        .join("tests")
        .join("real")
        .join("ocr_bill");
    if !dir.is_dir() {
        eprintln!("bỏ qua: chưa có {}", dir.display());
        return;
    }

    let mut images = 0usize;
    let mut dates = 0usize;
    let mut totals = 0usize;
    let mut sellers = 0usize;
    for entry in std::fs::read_dir(&dir).expect("đọc thư mục ảnh") {
        let path = entry.expect("entry").path();
        if !path.is_file() {
            continue;
        }
        let fields = xu_ocr::read_receipt(&path).expect("OCR ảnh");
        images += 1;
        dates += usize::from(fields.date.is_some());
        totals += usize::from(fields.total_minor.is_some());
        sellers += usize::from(fields.seller.is_some());
        eprintln!(
            "{}: date={} total={} seller={} vat={}",
            path.file_name().unwrap().to_string_lossy(),
            fields.date.is_some(),
            fields.total_minor.is_some(),
            fields.seller.is_some(),
            fields.vat_minor.is_some(),
        );
    }

    assert!(images >= 5, "cần ít nhất 5 ảnh để đánh giá, thấy {images}");
    // Windows OCR with en-US loses many Vietnamese diacritics; installing the
    // Vietnamese OCR pack should push these numbers up, not down.
    assert!(
        dates * 2 >= images,
        "chỉ đọc được ngày ở {dates}/{images} ảnh"
    );
    assert!(
        totals * 2 >= images,
        "chỉ đọc được tổng tiền ở {totals}/{images} ảnh"
    );
    assert!(
        sellers * 2 >= images,
        "chỉ đọc được người bán ở {sellers}/{images} ảnh"
    );
}
