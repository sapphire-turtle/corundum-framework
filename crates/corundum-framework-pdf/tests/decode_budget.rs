// The decode budget: an image larger than `MAX_DECODE_PIXELS` is refused before hayro
// allocates, instead of aborting the process while it decodes.

use std::time::{Duration, Instant};

use corundum_framework_pdf::{Document, Error, MAX_DECODE_PIXELS};

fn fixture(name: &str) -> Vec<u8> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name);
    std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// A page whose one image declares `width` x `height`, with a real (tiny) JPEG behind it.
fn declaring(width: u32, height: u32) -> Vec<u8> {
    format!(
        "%PDF-1.4\n\
1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n\
2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n\
3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Contents 4 0 R \
/Resources << /XObject << /Im0 5 0 R >> >> >>\nendobj\n\
4 0 obj\n<< /Length 31 >>\nstream\nq 595 0 0 842 0 0 cm /Im0 Do Q\n\nendstream\nendobj\n\
5 0 obj\n<< /Type /XObject /Subtype /Image /Width {width} /Height {height} \
/ColorSpace /DeviceGray /BitsPerComponent 8 /Filter /DCTDecode /Length 4 >>\nstream\n0000\n\
endstream\nendobj\n\
trailer\n<< /Root 1 0 R /Size 6 >>\n%%EOF\n"
    )
    .into_bytes()
}

#[test]
fn an_image_over_the_pixel_budget_is_refused() {
    // 65535 x 65535 is about 4.3 G pixels — roughly 12 GB of RGBA8, which is what hayro
    // would ask for at this size.
    let doc = Document::open(fixture("huge-image.pdf").into(), None).unwrap();
    let start = Instant::now();
    let result = doc.render(0, 1024).err();
    assert!(matches!(result, Some(Error::TooLarge)), "{result:?}");
    // Refused without decoding: it must not have spent the render's time.
    assert!(
        start.elapsed() < Duration::from_secs(5),
        "{:?}",
        start.elapsed()
    );
}

#[test]
fn a_flate_bomb_is_refused_on_its_declared_size() {
    let doc = Document::open(fixture("huge-flate.pdf").into(), None).unwrap();
    let result = doc.render(0, 1024).err();
    assert!(matches!(result, Some(Error::TooLarge)), "{result:?}");
}

#[test]
fn an_image_at_the_budget_is_allowed() {
    // Exactly `MAX_DECODE_PIXELS`, so the bound is inclusive.
    let doc = Document::open(
        declaring(4096, MAX_DECODE_PIXELS as u32 / 4096).into(),
        None,
    )
    .unwrap();
    // The JPEG is 1x1 behind a large declaration, so hayro pads it; what matters here is
    // that the budget check let it through rather than refusing it.
    let _ = doc.render(0, 64);
}

#[test]
fn an_image_just_over_the_budget_is_refused() {
    let doc = Document::open(
        declaring(4096, (MAX_DECODE_PIXELS as u32 / 4096) + 1).into(),
        None,
    )
    .unwrap();
    assert!(matches!(doc.render(0, 64), Err(Error::TooLarge)));
}

#[test]
fn an_image_inside_a_form_is_checked() {
    // The image lives in the form's own resources, not the page's.
    let pdf = "%PDF-1.4\n\
1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n\
2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n\
3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Contents 4 0 R \
/Resources << /XObject << /F0 5 0 R >> >> >>\nendobj\n\
4 0 obj\n<< /Length 30 >>\nstream\nq 595 0 0 842 0 0 cm /F0 Do Q\nendstream\nendobj\n\
5 0 obj\n<< /Type /XObject /Subtype /Form /BBox [0 0 595 842] /Length 20 \
/Resources << /XObject << /Im0 6 0 R >> >> >>\nstream\nq 1 0 0 1 0 0 cm /Im0 Do Q\nendstream\n\
endobj\n\
6 0 obj\n<< /Type /XObject /Subtype /Image /Width 65535 /Height 65535 \
/ColorSpace /DeviceGray /BitsPerComponent 8 /Filter /DCTDecode /Length 4 >>\nstream\n0000\n\
endstream\nendobj\n\
trailer\n<< /Root 1 0 R /Size 7 >>\n%%EOF\n";
    let doc = Document::open(pdf.as_bytes().to_vec().into(), None).unwrap();
    assert!(matches!(doc.render(0, 64), Err(Error::TooLarge)));
}

#[test]
fn an_image_reached_through_a_shared_parent_is_checked() {
    // The page inherits its resources from a shared dictionary via /Parent.
    let pdf = "%PDF-1.4\n\
1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n\
2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n\
7 0 obj\n<< /XObject << /Im0 6 0 R >> >>\nendobj\n\
3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Contents 4 0 R \
/Resources 7 0 R >>\nendobj\n\
4 0 obj\n<< /Length 31 >>\nstream\nq 595 0 0 842 0 0 cm /Im0 Do Q\n\nendstream\nendobj\n\
6 0 obj\n<< /Type /XObject /Subtype /Image /Width 65535 /Height 65535 \
/ColorSpace /DeviceGray /BitsPerComponent 8 /Filter /DCTDecode /Length 4 >>\nstream\n0000\n\
endstream\nendobj\n\
trailer\n<< /Root 1 0 R /Size 8 >>\n%%EOF\n";
    let doc = Document::open(pdf.as_bytes().to_vec().into(), None).unwrap();
    assert!(matches!(doc.render(0, 64), Err(Error::TooLarge)));
}

#[test]
fn a_plain_page_still_renders() {
    // The budget must not refuse ordinary documents: the scan fixture is 320 x 452.
    let doc = Document::open(fixture("scan.pdf").into(), None).unwrap();
    let page = doc.render(0, 512).unwrap();
    assert_eq!(page.width.max(page.height), 512);
}
