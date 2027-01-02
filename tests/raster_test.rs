//! Page rasterization: what lands where, in what color, and what is reported as not painted.
#![cfg(feature = "raster")]

use common::{assemble, page_pdf, page_pdf_with_xobjects, stream_object, to_unicode};
use unpdf::parser::raster::{FallbackFont, PageRegion, RasterGaps, RasterOptions, RasteredPage};
use unpdf::parser::PdfParser;

mod common;

const A4: &str = "/MediaBox[0 0 595 842]";

/// One pixel per point.
const PT: RasterOptions = RasterOptions {
    dpi: 72.0,
    region: PageRegion::Crop,
    fallback_fonts: Vec::new(),
};

fn render(pdf: &[u8], options: &RasterOptions) -> RasteredPage {
    PdfParser::from_bytes(pdf)
        .unwrap()
        .render_page(1, options)
        .unwrap()
}

/// The RGB of the pixel at `(x, y)`, counted from the top-left.
fn px(page: &RasteredPage, x: u32, y: u32) -> [u8; 3] {
    let i = ((y * page.width + x) * 4) as usize;
    [page.rgba[i], page.rgba[i + 1], page.rgba[i + 2]]
}

fn near(a: [u8; 3], b: [u8; 3]) -> bool {
    a.iter().zip(b).all(|(&x, y)| x.abs_diff(y) <= 6)
}

const WHITE: [u8; 3] = [255, 255, 255];

const RED: [u8; 3] = [255, 0, 0];

#[test]
fn a_filled_rectangle_lands_where_the_page_puts_it() {
    // A red square 100 pt from the left and 100 pt from the bottom.
    let page = render(&page_pdf("", A4, b"1 0 0 rg 100 100 50 50 re f"), &PT);
    assert_eq!((page.width, page.height), (595, 842));
    assert!(near(px(&page, 125, 842 - 125), RED));
    assert!(near(px(&page, 10, 10), WHITE));
    assert!(near(px(&page, 125, 842 - 200), WHITE));
    assert!(page.gaps.is_empty(), "{:?}", page.gaps);
}

#[test]
fn resolution_scales_the_page() {
    let page = render(&page_pdf("", A4, b""), &RasterOptions { dpi: 144.0, ..PT });
    assert_eq!((page.width, page.height), (1190, 1684));
}

#[test]
fn a_rotated_page_is_painted_as_displayed() {
    // /Rotate 90 turns the page clockwise: its bottom-left corner goes to the top-left.
    let page = render(
        &page_pdf("", &format!("{A4}/Rotate 90"), b"1 0 0 rg 0 0 50 50 re f"),
        &PT,
    );
    assert_eq!((page.width, page.height), (842, 595));
    assert!(near(px(&page, 25, 25), RED), "{:?}", px(&page, 25, 25));
    assert!(near(px(&page, 842 - 25, 595 - 25), WHITE));
}

#[test]
fn a_page_box_off_the_origin_starts_at_its_own_corner() {
    let page = render(
        &page_pdf(
            "",
            "/MediaBox[100 100 695 942]",
            b"1 0 0 rg 100 100 50 50 re f",
        ),
        &PT,
    );
    assert_eq!((page.width, page.height), (595, 842));
    // The box's lower-left corner is the bottom-left pixel.
    assert!(near(px(&page, 25, 842 - 25), RED));
}

#[test]
fn the_clip_bounds_what_is_painted() {
    // Clip to a 100 x 100 square, then fill the whole page.
    let page = render(
        &page_pdf(
            "",
            A4,
            b"q 200 200 100 100 re W n 1 0 0 rg 0 0 595 842 re f Q",
        ),
        &PT,
    );
    assert!(near(px(&page, 250, 842 - 250), RED));
    assert!(near(px(&page, 100, 842 - 100), WHITE));
}

#[test]
fn a_stroke_draws_the_outline_only() {
    let page = render(
        &page_pdf("", A4, b"0 0 1 RG 4 w 100 100 m 300 100 l S"),
        &PT,
    );
    assert!(near(px(&page, 200, 842 - 100), [0, 0, 255]));
    assert!(near(px(&page, 200, 842 - 120), WHITE));
}

#[test]
fn colors_in_each_device_space() {
    let page = render(
        &page_pdf(
            "",
            A4,
            b"0.5 g 0 0 100 100 re f  0 1 0 rg 100 0 100 100 re f  0 0 0 1 k 200 0 100 100 re f",
        ),
        &PT,
    );
    assert!(near(px(&page, 50, 842 - 50), [128, 128, 128]));
    assert!(near(px(&page, 150, 842 - 50), [0, 255, 0]));
    // A full black ink on the press, not pure black.
    assert!(near(px(&page, 250, 842 - 50), [35, 31, 32]));
}

#[test]
fn a_full_page_image_covers_the_page() {
    // `/Im0` is one gray (0x80) pixel.
    let page = render(&page_pdf("", A4, b"q 595 0 0 842 0 0 cm /Im0 Do Q"), &PT);
    assert!(near(px(&page, 300, 400), [128, 128, 128]));
    assert!(page.gaps.is_empty());
}

#[test]
fn an_inline_image_is_painted_and_the_content_after_it_still_is() {
    // 2 x 1 RGB, red then blue, written raw between `ID` and `EI`; a green square after it.
    let mut content = b"q 200 0 0 100 50 50 cm BI /W 2 /H 1 /CS /RGB /BPC 8 ID ".to_vec();
    content.extend_from_slice(&[0xFF, 0x00, 0x00, 0x00, 0x00, 0xFF]);
    content.extend_from_slice(b"\nEI Q 0 1 0 rg 400 400 50 50 re f");
    let page = render(&page_pdf("", A4, &content), &PT);
    assert!(
        near(px(&page, 100, 842 - 100), RED),
        "{:?}",
        px(&page, 100, 742)
    );
    assert!(
        near(px(&page, 200, 842 - 100), [0, 0, 255]),
        "{:?}",
        px(&page, 200, 742)
    );
    assert!(near(px(&page, 425, 842 - 425), [0, 255, 0]));
    assert!(page.gaps.is_empty(), "{:?}", page.gaps);
}

#[test]
fn an_inline_image_reads_abbreviated_filters_and_a_dictionary_ending_against_id() {
    // One gray 0x80 pixel, hex-encoded; the dictionary's last value ends in `]`, right
    // against `ID`.
    let page = render(
        &page_pdf(
            "",
            A4,
            b"q 100 0 0 100 0 0 cm BI /W 1 /H 1 /CS /G /BPC 8 /F [/AHx]ID 80> EI Q",
        ),
        &PT,
    );
    assert!(
        near(px(&page, 50, 842 - 50), [128, 128, 128]),
        "{:?}",
        px(&page, 50, 792)
    );
    assert!(page.gaps.is_empty(), "{:?}", page.gaps);
}

#[test]
fn an_inline_stencil_mask_paints_the_fill_color() {
    // 2 x 1 stencil: the left bit (0) marks.
    let mut content = b"1 0 0 rg q 200 0 0 100 50 50 cm BI /W 2 /H 1 /IM true ID ".to_vec();
    content.push(0b0100_0000);
    content.extend_from_slice(b" EI Q");
    let page = render(&page_pdf("", A4, &content), &PT);
    assert!(
        near(px(&page, 100, 842 - 100), RED),
        "{:?}",
        px(&page, 100, 742)
    );
    assert!(
        near(px(&page, 200, 842 - 100), WHITE),
        "{:?}",
        px(&page, 200, 742)
    );
    assert!(page.gaps.is_empty(), "{:?}", page.gaps);
}

#[test]
fn an_inline_image_that_does_not_read_is_reported() {
    let page = render(
        &page_pdf("", A4, b"BI /W 1 /H 1 /CS /Unknown /BPC 8 ID x EI"),
        &PT,
    );
    assert_eq!(
        page.gaps.images + page.gaps.inline_images,
        1,
        "{:?}",
        page.gaps
    );
}

/// Red to blue, linearly.
const RED_TO_BLUE: &str = "<</FunctionType 2/Domain[0 1]/C0[1 0 0]/C1[0 0 1]/N 1>>";

/// Shading resources inherited from the Pages node: `/Sh` is `shading`.
fn with_shading(shading: &str) -> String {
    format!("/Resources<</Shading<</Sh {shading}>>>>")
}

#[test]
fn an_axial_shading_runs_from_its_start_color_to_its_end_color() {
    let shading = format!(
        "<</ShadingType 2/ColorSpace/DeviceRGB/Coords[0 0 595 0]/Function {RED_TO_BLUE}\
          /Extend[true true]>>"
    );
    let page = render(&page_pdf(&with_shading(&shading), A4, b"/Sh sh"), &PT);
    assert!(near(px(&page, 2, 400), RED), "{:?}", px(&page, 2, 400));
    assert!(
        near(px(&page, 592, 400), [0, 0, 255]),
        "{:?}",
        px(&page, 592, 400)
    );
    let mid = px(&page, 297, 400);
    assert!(near(mid, [128, 0, 128]), "{mid:?}");
    assert!(page.gaps.is_empty(), "{:?}", page.gaps);
}

#[test]
fn a_shading_that_does_not_extend_stops_at_its_ends() {
    let shading = format!(
        "<</ShadingType 2/ColorSpace/DeviceRGB/Coords[100 0 200 0]/Function {RED_TO_BLUE}>>"
    );
    let page = render(&page_pdf(&with_shading(&shading), A4, b"/Sh sh"), &PT);
    assert!(near(px(&page, 50, 400), WHITE), "{:?}", px(&page, 50, 400));
    assert!(
        near(px(&page, 150, 400), [128, 0, 128]),
        "{:?}",
        px(&page, 150, 400)
    );
    assert!(
        near(px(&page, 250, 400), WHITE),
        "{:?}",
        px(&page, 250, 400)
    );
}

#[test]
fn a_radial_shading_runs_between_its_circles() {
    // Red at the centre to blue at radius 100, nothing past it.
    let shading = format!(
        "<</ShadingType 3/ColorSpace/DeviceRGB/Coords[300 400 0 300 400 100]/Function {RED_TO_BLUE}>>"
    );
    let page = render(&page_pdf(&with_shading(&shading), A4, b"/Sh sh"), &PT);
    assert!(
        near(px(&page, 300, 842 - 400), RED),
        "{:?}",
        px(&page, 300, 442)
    );
    assert!(
        near(px(&page, 350, 842 - 400), [128, 0, 128]),
        "{:?}",
        px(&page, 350, 442)
    );
    assert!(
        near(px(&page, 300, 842 - 550), WHITE),
        "{:?}",
        px(&page, 300, 292)
    );
}

#[test]
fn a_shading_pattern_fills_a_path() {
    // The pattern's shading is placed in the page's default space, not the current one.
    let resources = format!(
        "/Resources<</Pattern<</P0<</PatternType 2/Shading<</ShadingType 2/ColorSpace/DeviceRGB\
          /Coords[100 0 300 0]/Function {RED_TO_BLUE}/Extend[true true]>>>>>>>>"
    );
    let page = render(
        &page_pdf(
            &resources,
            A4,
            b"q 1 0 0 1 50 0 cm /Pattern cs /P0 scn 50 100 200 200 re f Q",
        ),
        &PT,
    );
    // The rectangle spans x 100..300 on the page; the gradient runs over the same span.
    assert!(
        near(px(&page, 102, 842 - 200), RED),
        "{:?}",
        px(&page, 102, 642)
    );
    assert!(
        near(px(&page, 200, 842 - 200), [128, 0, 128]),
        "{:?}",
        px(&page, 200, 642)
    );
    assert!(
        near(px(&page, 200, 842 - 50), WHITE),
        "{:?}",
        px(&page, 200, 792)
    );
    assert!(page.gaps.is_empty(), "{:?}", page.gaps);
}

#[test]
fn a_shading_pattern_inside_a_form_is_placed_in_the_form_s_space() {
    // The form is moved 100 pt right; its pattern runs over x 0..200 of the form's space,
    // which is 100..300 on the page.
    let content = b"/Pattern cs /P0 scn 0 100 200 200 re f";
    let form = stream_object(
        &format!(
            "<</Type/XObject/Subtype/Form/BBox[0 0 595 842]/Matrix[1 0 0 1 100 0]\
              /Resources<</Pattern<</P0<</PatternType 2/Shading<</ShadingType 2\
              /ColorSpace/DeviceRGB/Coords[0 0 200 0]/Function {RED_TO_BLUE}/Extend[true true]>>\
              >>>>>>/Length {}>>",
            content.len()
        ),
        content,
    );
    let page = render(
        &page_pdf_with_xobjects(A4, b"/Fm Do", vec![("Fm", form)]),
        &PT,
    );
    assert!(
        near(px(&page, 200, 842 - 200), [128, 0, 128]),
        "{:?}",
        px(&page, 200, 642)
    );
    assert!(
        near(px(&page, 102, 842 - 200), RED),
        "{:?}",
        px(&page, 102, 642)
    );
    assert!(page.gaps.is_empty(), "{:?}", page.gaps);
}

#[test]
fn a_stitched_function_shades_each_part() {
    // Red to blue over the first half, then blue to green.
    let function = "<</FunctionType 3/Domain[0 1]/Bounds[0.5]/Encode[0 1 0 1]/Functions[\
                    <</FunctionType 2/Domain[0 1]/C0[1 0 0]/C1[0 0 1]/N 1>>\
                    <</FunctionType 2/Domain[0 1]/C0[0 0 1]/C1[0 1 0]/N 1>>]>>";
    let shading = format!(
        "<</ShadingType 2/ColorSpace/DeviceRGB/Coords[0 0 400 0]/Function {function}\
          /Extend[true true]>>"
    );
    let page = render(&page_pdf(&with_shading(&shading), A4, b"/Sh sh"), &PT);
    assert!(
        near(px(&page, 200, 400), [0, 0, 255]),
        "{:?}",
        px(&page, 200, 400)
    );
    assert!(
        near(px(&page, 300, 400), [0, 128, 128]),
        "{:?}",
        px(&page, 300, 400)
    );
}

#[test]
fn a_shading_with_a_bounding_box_paints_only_inside_it() {
    // A red-to-blue axis across the page, bounded to x 100..200, under a moved origin.
    let shading = format!(
        "<</ShadingType 2/ColorSpace/DeviceRGB/Coords[0 0 400 0]/Function {RED_TO_BLUE}\
          /Extend[true true]/BBox[100 0 200 842]>>"
    );
    let page = render(
        &page_pdf(&with_shading(&shading), A4, b"q 1 0 0 1 100 0 cm /Sh sh Q"),
        &PT,
    );
    // Shading space is user space: x 100..200 there is 200..300 on the page.
    assert!(
        near(px(&page, 150, 400), WHITE),
        "{:?}",
        px(&page, 150, 400)
    );
    assert!(
        near(px(&page, 300 - 2, 400), [128, 0, 128]),
        "{:?}",
        px(&page, 298, 400)
    );
    assert!(
        near(px(&page, 350, 400), WHITE),
        "{:?}",
        px(&page, 350, 400)
    );
}

#[test]
fn a_shading_this_does_not_read_is_reported() {
    // A free-form triangle mesh (type 4).
    let page = render(
        &page_pdf(
            &with_shading("<</ShadingType 4/ColorSpace/DeviceRGB>>"),
            A4,
            b"/Sh sh",
        ),
        &PT,
    );
    assert_eq!(page.gaps.shadings, 1, "{:?}", page.gaps);
}

/// A page showing `content` with `/T3`, a Type 3 font whose 1000-unit glyph space is a text
/// space unit: `a` (code 97) is an uncolored square that sets blue in vain, `b` a colored
/// green half-width bar.
fn type3_pdf(content: &[u8]) -> Vec<u8> {
    let a = b"1000 0 0 0 1000 1000 d1 0 0 1 rg 0 0 1000 1000 re f";
    let b = b"1000 0 d0 0 1 0 rg 0 0 500 1000 re f";
    assemble(vec![
        b"<</Type/Catalog/Pages 2 0 R>>".to_vec(),
        b"<</Type/Pages/Kids[3 0 R]/Count 1>>".to_vec(),
        b"<</Type/Page/Parent 2 0 R/MediaBox[0 0 595 842]/Resources<</Font<</T3 5 0 R>>>>\
          /Contents 4 0 R>>"
            .to_vec(),
        stream_object(&format!("<</Length {}>>", content.len()), content),
        b"<</Type/Font/Subtype/Type3/FontBBox[0 0 1000 1000]/FontMatrix[0.001 0 0 0.001 0 0]\
          /CharProcs<</a 6 0 R/b 7 0 R>>/Encoding<</Type/Encoding/Differences[97/a/b]>>\
          /FirstChar 97/LastChar 98/Widths[1000 1000]/Resources<<>>>>"
            .to_vec(),
        stream_object(&format!("<</Length {}>>", a.len()), a),
        stream_object(&format!("<</Length {}>>", b.len()), b),
    ])
}

#[test]
fn a_type3_font_s_glyphs_are_drawn_by_their_procedures() {
    let page = render(
        &type3_pdf(b"1 0 0 rg BT /T3 50 Tf 100 100 Td (ab) Tj (a) Tj ET 300 300 10 10 re f"),
        &PT,
    );
    // `a`: the current fill (red), not the blue its procedure sets.
    assert!(
        near(px(&page, 125, 842 - 125), RED),
        "{:?}",
        px(&page, 125, 717)
    );
    // `b`: its own green, half a glyph wide, after `a`'s 50 pt advance.
    assert!(
        near(px(&page, 160, 842 - 125), [0, 255, 0]),
        "{:?}",
        px(&page, 160, 717)
    );
    assert!(
        near(px(&page, 190, 842 - 125), WHITE),
        "{:?}",
        px(&page, 190, 717)
    );
    // The next `a` is red again: `b`'s color stayed inside its procedure.
    assert!(
        near(px(&page, 225, 842 - 125), RED),
        "{:?}",
        px(&page, 225, 717)
    );
    // So is what is painted after the text.
    assert!(
        near(px(&page, 305, 842 - 305), RED),
        "{:?}",
        px(&page, 305, 537)
    );
    assert!(page.gaps.is_empty(), "{:?}", page.gaps);
}

#[test]
fn a_code_with_no_glyph_procedure_is_reported() {
    let page = render(&type3_pdf(b"BT /T3 50 Tf 100 100 Td (z) Tj ET"), &PT);
    assert_eq!(page.gaps.text_runs, 1, "{:?}", page.gaps);
}

#[test]
fn a_jpeg_image_is_decoded() {
    let jpeg = include_bytes!("fixtures/solid_red_4x2.jpg");
    let image = stream_object(
        &format!(
            "<</Type/XObject/Subtype/Image/Width 4/Height 2/ColorSpace/DeviceRGB\
              /BitsPerComponent 8/Filter/DCTDecode/Length {}>>",
            jpeg.len()
        ),
        jpeg,
    );
    let page = render(
        &page_pdf_with_xobjects(A4, b"q 200 0 0 100 50 50 cm /J Do Q", vec![("J", image)]),
        &PT,
    );
    assert!(
        near(px(&page, 150, 842 - 100), [200, 30, 40]),
        "{:?}",
        px(&page, 150, 742)
    );
    assert!(near(px(&page, 20, 20), WHITE));
    assert!(page.gaps.is_empty(), "{:?}", page.gaps);
}

/// A page drawing a 16 x 8 CMYK JPEG over x 50..250, y 50..150, with `entries` in its dictionary.
fn cmyk_jpeg_page(jpeg: &[u8], entries: &str) -> RasteredPage {
    let image = stream_object(
        &format!(
            "<</Type/XObject/Subtype/Image/Width 16/Height 8/ColorSpace/DeviceCMYK              /BitsPerComponent 8/Filter/DCTDecode{entries}/Length {}>>",
            jpeg.len()
        ),
        jpeg,
    );
    render(
        &page_pdf_with_xobjects(A4, b"q 200 0 0 100 50 50 cm /J Do Q", vec![("J", image)]),
        &PT,
    )
}

#[test]
fn a_cmyk_jpeg_is_read_through_its_decode_array() {
    // Written the way Photoshop does: stored inverted (255 = no ink), left white, right cyan.
    let jpeg = include_bytes!("fixtures/halves_white_cyan_16x8_cmyk.jpg");
    let page = cmyk_jpeg_page(jpeg, "/Decode[1 0 1 0 1 0 1 0]");
    assert!(
        near(px(&page, 80, 842 - 100), WHITE),
        "{:?}",
        px(&page, 80, 742)
    );
    assert!(
        near(px(&page, 220, 842 - 100), [0, 174, 239]),
        "{:?}",
        px(&page, 220, 742)
    );
    assert!(page.gaps.is_empty(), "{:?}", page.gaps);
}

#[test]
fn a_ycck_jpeg_without_a_decode_array_keeps_its_light_and_dark() {
    // Adobe transform 2 (YCCK): left (Y 200, Cb 128, Cr 128, K 0), right (100, 128, 128, 128).
    // libjpeg's conversion gives C = M = Y' = 255 - Y, read as ink amounts and converted like
    // any CMYK: a light warm gray, and a dark one under half a K ink.
    let jpeg = include_bytes!("fixtures/halves_ycck_16x8.jpg");
    let page = cmyk_jpeg_page(jpeg, "");
    assert!(
        near(px(&page, 80, 842 - 100), [199, 190, 187]),
        "{:?}",
        px(&page, 80, 742)
    );
    assert!(
        near(px(&page, 220, 842 - 100), [70, 62, 60]),
        "{:?}",
        px(&page, 220, 742)
    );
}

/// A page drawing the 4 x 2 red JPEG over x 50..250, y 50..150 with `/SMask` object `mask`
/// (the second XObject, object 6).
fn masked_jpeg_page(mask: Vec<u8>) -> RasteredPage {
    let jpeg = include_bytes!("fixtures/solid_red_4x2.jpg");
    let image = stream_object(
        &format!(
            "<</Type/XObject/Subtype/Image/Width 4/Height 2/ColorSpace/DeviceRGB\
              /BitsPerComponent 8/Filter/DCTDecode/SMask 6 0 R/Length {}>>",
            jpeg.len()
        ),
        jpeg,
    );
    render(
        &page_pdf_with_xobjects(
            A4,
            b"q 200 0 0 100 50 50 cm /J Do Q",
            vec![("J", image), ("M", mask)],
        ),
        &PT,
    )
}

#[test]
fn an_image_soft_mask_coded_as_a_jpeg_is_applied() {
    // White on the left half, black on the right: the right half of the image is not drawn.
    let jpeg = include_bytes!("fixtures/halves_white_black_4x2_gray.jpg");
    let mask = stream_object(
        &format!(
            "<</Type/XObject/Subtype/Image/Width 4/Height 2/ColorSpace/DeviceGray\
              /BitsPerComponent 8/Filter/DCTDecode/Length {}>>",
            jpeg.len()
        ),
        jpeg,
    );
    let page = masked_jpeg_page(mask);
    assert!(
        near(px(&page, 100, 842 - 100), [200, 30, 40]),
        "{:?}",
        px(&page, 100, 742)
    );
    assert!(
        near(px(&page, 200, 842 - 100), WHITE),
        "{:?}",
        px(&page, 200, 742)
    );
    assert!(page.gaps.is_empty(), "{:?}", page.gaps);
}

#[test]
fn an_image_whose_jpeg_soft_mask_is_refused_is_counted_and_not_painted_unmasked() {
    let halves = include_bytes!("fixtures/halves_white_black_4x2_gray.jpg");
    let end = halves.len() - 2;
    let marker_after_the_scan = [
        &halves[..end],
        &[
            0xFF, 0xEE, 0x00, 0x0E, b'A', b'd', b'o', b'b', b'e', 0x00, 0x64, 0x00, 0x00, 0x00,
            0x00, 0x00,
        ],
        &halves[end..],
    ]
    .concat();
    let mask = stream_object(
        &format!(
            "<</Type/XObject/Subtype/Image/Width 4/Height 2/ColorSpace/DeviceGray\
              /BitsPerComponent 8/Filter/DCTDecode/Length {}>>",
            marker_after_the_scan.len()
        ),
        &marker_after_the_scan,
    );
    let page = masked_jpeg_page(mask);
    assert_eq!(page.gaps.images, 1, "{:?}", page.gaps);
    for x in [100, 200] {
        assert!(
            near(px(&page, x, 842 - 100), WHITE),
            "{x}: {:?}",
            px(&page, x, 742)
        );
    }
}

#[test]
fn an_image_soft_mask_of_another_size_covers_the_same_square() {
    // 2 x 2 mask over a 4 x 2 image: opaque top-left and bottom-right, clear elsewhere.
    let mask = stream_object(
        "<</Type/XObject/Subtype/Image/Width 2/Height 2/ColorSpace/DeviceGray\
          /BitsPerComponent 8/Length 4>>",
        &[255, 0, 0, 255],
    );
    let page = masked_jpeg_page(mask);
    let at = |x: u32, y: u32| px(&page, x, 842 - y);
    assert!(
        near(at(100, 130), [200, 30, 40]),
        "top-left {:?}",
        at(100, 130)
    );
    assert!(near(at(200, 130), WHITE), "top-right {:?}", at(200, 130));
    assert!(near(at(100, 70), WHITE), "bottom-left {:?}", at(100, 70));
    assert!(
        near(at(200, 70), [200, 30, 40]),
        "bottom-right {:?}",
        at(200, 70)
    );
    assert!(page.gaps.is_empty(), "{:?}", page.gaps);
}

/// Four 1-point-wide columns of a mask over a solid 1 x 1 red image drawn over x 50..250,
/// y 50..150, on a green page: `entry` names the mask, object 6.
fn fine_mask_page(entry: &str, mask: Vec<u8>) -> RasteredPage {
    let image = stream_object(
        &format!(
            "<</Type/XObject/Subtype/Image/Width 1/Height 1/ColorSpace/DeviceRGB\
              /BitsPerComponent 8/{entry} 6 0 R/Length 3>>"
        ),
        &[255, 0, 0],
    );
    render(
        &page_pdf_with_xobjects(
            A4,
            b"0 1 0 rg 0 0 595 842 re f q 200 0 0 100 50 50 cm /J Do Q",
            vec![("J", image), ("M", mask)],
        ),
        &PT,
    )
}

/// Check what shows in the middle of each quarter of the image's width.
fn assert_quarters(page: &RasteredPage, expected: [[u8; 3]; 4], what: &str) {
    let found = [75, 125, 175, 225].map(|x| px(page, x, 842 - 100));
    assert!(
        found.iter().zip(expected).all(|(f, e)| near(*f, e)),
        "{what}: {found:?}, not {expected:?}"
    );
}

#[test]
fn a_mask_finer_than_its_image_is_applied_at_its_own_resolution() {
    let green = [0, 255, 0];
    let soft = stream_object(
        "<</Type/XObject/Subtype/Image/Width 4/Height 1/ColorSpace/DeviceGray\
          /BitsPerComponent 8/Length 4>>",
        &[255, 0, 255, 0],
    );
    let page = fine_mask_page("SMask", soft);
    assert_quarters(&page, [RED, green, RED, green], "soft mask");
    assert!(page.gaps.is_empty(), "{:?}", page.gaps);
}

#[test]
fn an_explicit_mask_hides_the_image_where_the_stencil_does_not_mark() {
    let green = [0, 255, 0];
    for (entries, expected) in [
        // A sample of 1 is masked out (ISO 32000-1 8.9.6.3), and of 0 with `/Decode [1 0]`.
        ("/ImageMask true", [green, RED, RED, green]),
        (
            "/ImageMask true/BitsPerComponent 1",
            [green, RED, RED, green],
        ),
        ("/ImageMask true/Decode[1 0]", [RED, green, green, RED]),
    ] {
        let mask = stream_object(
            &format!("<</Type/XObject/Subtype/Image/Width 4/Height 1{entries}/Length 1>>"),
            &[0b1001_0000],
        );
        let page = fine_mask_page("Mask", mask);
        assert_quarters(&page, expected, entries);
        assert!(page.gaps.is_empty(), "{entries}: {:?}", page.gaps);
    }
}

#[test]
fn an_image_whose_explicit_mask_does_not_decode_is_counted_and_not_painted_unmasked() {
    let mask = stream_object(
        "<</Type/XObject/Subtype/Image/Width 4/Height 100/ImageMask true/Filter/JPXDecode\
          /Length 1>>",
        &[0],
    );
    let page = fine_mask_page("Mask", mask);
    assert_eq!(page.gaps.images, 1, "{:?}", page.gaps);
    assert_quarters(&page, [[0, 255, 0]; 4], "undecoded mask");
}

/// A spot color that is green at full tint and white at none, approximated in CMYK:
/// full tint is (1, 0, .71, .43), which is RGB (0, 110, 81) on the press.
const SPOT_GREEN: &str = "[/Separation/Spot/DeviceCMYK    <</FunctionType 2/Domain[0 1]/C0[0 0 0 0]/C1[1 0 .71 .43]/N 1>>]";

const GREEN: [u8; 3] = [0, 110, 81];

fn spot_resources(space: &str) -> String {
    format!("/Resources<</ColorSpace<</S0 {space}>>>>")
}

#[test]
fn a_separation_color_comes_out_in_its_alternate_space() {
    let page = render(
        &page_pdf(
            &spot_resources(SPOT_GREEN),
            A4,
            b"/S0 cs 1 scn 100 100 100 100 re f 0.5 scn 300 100 100 100 re f 0 scn 500 100 50 50 re f",
        ),
        &PT,
    );
    let at = |x: u32, y: u32| px(&page, x, 842 - y);
    assert!(near(at(150, 150), GREEN), "full {:?}", at(150, 150));
    // Half tint: CMYK (.5, 0, .355, .215).
    assert!(
        near(at(350, 150), [100, 167, 150]),
        "half {:?}",
        at(350, 150)
    );
    assert!(near(at(520, 120), WHITE), "none {:?}", at(520, 120));
    assert!(page.gaps.is_empty(), "{:?}", page.gaps);
}

#[test]
fn a_separation_space_starts_at_full_tint() {
    let page = render(
        &page_pdf(
            &spot_resources(SPOT_GREEN),
            A4,
            b"/S0 cs 100 100 100 100 re f /S0 CS 20 w 300 100 m 400 100 l S",
        ),
        &PT,
    );
    assert!(near(px(&page, 150, 842 - 150), GREEN));
    // The stroke has its own space, and it too starts at full tint.
    assert!(near(px(&page, 350, 842 - 100), GREEN));
}

#[test]
fn a_separation_over_gray_follows_a_stitched_transform() {
    // Gray falls from 1 to .5 over tints [0, .5] and from .5 to 0 over [.5, 1]: tint .25 is .75.
    let space = "[/Separation/Black/DeviceGray<</FunctionType 3/Domain[0 1]/Bounds[0.5]        /Encode[0 1 0 1]/Functions[        <</FunctionType 2/Domain[0 1]/C0[1]/C1[0.5]/N 1>>        <</FunctionType 2/Domain[0 1]/C0[0.5]/C1[0]/N 1>>]>>]";
    let page = render(
        &page_pdf(
            &spot_resources(space),
            A4,
            b"/S0 cs 0.25 scn 100 100 100 100 re f 1 scn 300 100 100 100 re f",
        ),
        &PT,
    );
    let at = |x: u32, y: u32| px(&page, x, 842 - y);
    assert!(near(at(150, 150), [191, 191, 191]), "{:?}", at(150, 150));
    assert!(near(at(350, 150), [0, 0, 0]), "{:?}", at(350, 150));
}

#[test]
fn a_shading_in_a_separation_space_runs_through_its_transform() {
    let shading = format!(
        "<</ShadingType 2/ColorSpace{SPOT_GREEN}/Coords[0 0 595 0]          /Function<</FunctionType 2/Domain[0 1]/C0[0]/C1[1]/N 1>>/Extend[true true]>>"
    );
    let page = render(&page_pdf(&with_shading(&shading), A4, b"/Sh sh"), &PT);
    assert!(near(px(&page, 2, 400), WHITE), "{:?}", px(&page, 2, 400));
    assert!(
        near(px(&page, 592, 400), GREEN),
        "{:?}",
        px(&page, 592, 400)
    );
    assert!(page.gaps.is_empty(), "{:?}", page.gaps);
}

#[test]
fn an_image_in_a_separation_space_is_converted_through_its_transform() {
    // Two samples: tint 0 (white) and tint 1 (the spot green).
    let image = stream_object(
        &format!(
            "<</Type/XObject/Subtype/Image/Width 2/Height 1/ColorSpace{SPOT_GREEN}              /BitsPerComponent 8/Length 2>>"
        ),
        &[0, 255],
    );
    let page = render(
        &page_pdf_with_xobjects(A4, b"q 200 0 0 100 50 50 cm /J Do Q", vec![("J", image)]),
        &PT,
    );
    assert!(
        near(px(&page, 70, 842 - 100), WHITE),
        "{:?}",
        px(&page, 70, 742)
    );
    assert!(
        near(px(&page, 230, 842 - 100), GREEN),
        "{:?}",
        px(&page, 230, 742)
    );
    assert!(page.gaps.is_empty(), "{:?}", page.gaps);
}

#[test]
fn a_gray_jpeg_in_a_tint_space_is_read_through_its_transform() {
    // 4 x 2: the left half is sample 255 (full tint of a black ink: black), the right sample 0
    // (no ink: white) -- the opposite of reading the samples as brightness.
    let jpeg = include_bytes!("fixtures/halves_white_black_4x2_gray.jpg");
    let image = stream_object(
        &format!(
            "<</Type/XObject/Subtype/Image/Width 4/Height 2              /ColorSpace[/Separation/Black/DeviceGray<</FunctionType 2/Domain[0 1]/C0[1]/C1[0]/N 1>>]              /BitsPerComponent 8/Filter/DCTDecode/Length {}>>",
            jpeg.len()
        ),
        jpeg,
    );
    let page = render(
        &page_pdf_with_xobjects(A4, b"q 200 0 0 100 50 50 cm /J Do Q", vec![("J", image)]),
        &PT,
    );
    assert!(
        near(px(&page, 100, 842 - 100), [0, 0, 0]),
        "{:?}",
        px(&page, 100, 742)
    );
    assert!(
        near(px(&page, 200, 842 - 100), WHITE),
        "{:?}",
        px(&page, 200, 742)
    );
    assert!(page.gaps.is_empty(), "{:?}", page.gaps);
}

#[test]
fn a_four_component_jpeg_in_a_devicen_space_is_read_through_its_transform() {
    let draw = |jpeg: &[u8]| {
        let image = stream_object(
            &format!(
                "<</Type/XObject/Subtype/Image/Width 16/Height 8\
                  /ColorSpace[/DeviceN[/A/B/C/D]/DeviceCMYK 6 0 R]/BitsPerComponent 8\
                  /Filter/DCTDecode/Decode[1 0 1 0 1 0 1 0]/Length {}>>",
                jpeg.len()
            ),
            jpeg,
        );
        let each_ink_to_the_next = b"{ 4 1 roll }";
        let transform = stream_object(
            &format!(
                "<</FunctionType 4/Domain[0 1 0 1 0 1 0 1]/Range[0 1 0 1 0 1 0 1]/Length {}>>",
                each_ink_to_the_next.len()
            ),
            each_ink_to_the_next,
        );
        render(
            &page_pdf_with_xobjects(
                A4,
                b"q 200 0 0 100 50 50 cm /J Do Q",
                vec![("J", image), ("T", transform)],
            ),
            &PT,
        )
    };
    let page = draw(include_bytes!("fixtures/halves_white_cyan_16x8_cmyk.jpg"));
    let cyan_handed_on_as_magenta = [237, 2, 140];
    assert!(near(px(&page, 80, 742), WHITE), "{:?}", px(&page, 80, 742));
    assert!(
        near(px(&page, 220, 742), cyan_handed_on_as_magenta),
        "{:?}",
        px(&page, 220, 742)
    );
    assert!(page.gaps.is_empty(), "{:?}", page.gaps);
    let ycck = draw(include_bytes!("fixtures/halves_ycck_16x8.jpg"));
    assert_eq!(ycck.gaps.images, 1, "{:?}", ycck.gaps);
}

/// A page drawing a JPEG of `width` x `height` pixels in `space` over x 50..250, y 50..150.
fn jpeg_in_space_page(space: &str, (width, height): (u32, u32), jpeg: &[u8]) -> RasteredPage {
    let image = stream_object(
        &format!(
            "<</Type/XObject/Subtype/Image/Width {width}/Height {height}/ColorSpace{space}\
              /BitsPerComponent 8/Filter/DCTDecode/Length {}>>",
            jpeg.len()
        ),
        jpeg,
    );
    render(
        &page_pdf_with_xobjects(A4, b"q 200 0 0 100 50 50 cm /J Do Q", vec![("J", image)]),
        &PT,
    )
}

#[test]
fn a_jpeg_in_a_space_that_does_not_take_its_components_is_counted() {
    let red = (4, 2, &include_bytes!("fixtures/solid_red_4x2.jpg")[..]);
    let gray = (
        4,
        2,
        &include_bytes!("fixtures/halves_white_black_4x2_gray.jpg")[..],
    );
    let cmyk = (
        16,
        8,
        &include_bytes!("fixtures/halves_white_cyan_16x8_cmyk.jpg")[..],
    );
    for (label, space, (width, height, jpeg)) in [
        (
            "three components in a Separation",
            "[/Separation/X/DeviceGray<</FunctionType 2/Domain[0 1]/C0[1]/C1[0]/N 1>>]",
            red,
        ),
        (
            "a DeviceN whose transform does not read",
            "[/DeviceN[/A/B/C]/DeviceRGB<</FunctionType 9>>]",
            red,
        ),
        ("three components in DeviceGray", "/DeviceGray", red),
        ("four components in DeviceGray", "/DeviceGray", cmyk),
        ("one component in DeviceRGB", "/DeviceRGB", gray),
        ("four components in DeviceRGB", "/DeviceRGB", cmyk),
        ("one component in DeviceCMYK", "/DeviceCMYK", gray),
        ("three components in DeviceCMYK", "/DeviceCMYK", red),
    ] {
        let page = jpeg_in_space_page(space, (width, height), jpeg);
        assert_eq!(page.gaps.images, 1, "{label}: {:?}", page.gaps);
        assert!(near(px(&page, 150, 742), WHITE), "{label}");
    }
}

#[test]
fn a_gray_jpeg_in_an_indexed_space_is_looked_up_in_its_palette() {
    let palette: String = (0..=255u8)
        .map(|i| format!("{i:02X}{:02X}00", 255 - i))
        .collect();
    let page = jpeg_in_space_page(
        &format!("[/Indexed/DeviceRGB 255<{palette}>]"),
        (4, 2),
        include_bytes!("fixtures/halves_white_black_4x2_gray.jpg"),
    );
    assert!(near(px(&page, 100, 742), RED), "{:?}", px(&page, 100, 742));
    assert!(
        near(px(&page, 200, 742), [0, 255, 0]),
        "{:?}",
        px(&page, 200, 742)
    );
    assert!(page.gaps.is_empty(), "{:?}", page.gaps);
}

/// A page drawing a JPEG of `width` x 8 pixels in `space`, with `entries` in its dictionary, over
/// x 50..250, y 50..150; object 6 is a calculator function handing on `inputs` inputs as they
/// are.
fn identity_jpeg_page(
    width: u32,
    space: &str,
    entries: &str,
    inputs: usize,
    jpeg: &[u8],
) -> RasteredPage {
    let image = stream_object(
        &format!(
            "<</Type/XObject/Subtype/Image/Width {width}/Height 8/ColorSpace{space}\
              /BitsPerComponent 8/Filter/DCTDecode{entries}/Length {}>>",
            jpeg.len()
        ),
        jpeg,
    );
    let identity = stream_object(
        &format!(
            "<</FunctionType 4/Domain[{0}]/Range[{0}]/Length 3>>",
            "0 1 ".repeat(inputs)
        ),
        b"{ }",
    );
    render(
        &page_pdf_with_xobjects(
            A4,
            b"q 200 0 0 100 50 50 cm /J Do Q",
            vec![("J", image), ("T", identity)],
        ),
        &PT,
    )
}

#[test]
fn a_jpeg_is_turned_back_from_ycbcr_as_its_adobe_marker_or_else_its_color_transform_says() {
    let stored = [191, 64, 204];
    let marked = include_bytes!("fixtures/solid_untransformed_8x8.jpg");
    let unmarked = include_bytes!("fixtures/solid_untransformed_8x8_no_marker.jpg");
    let devicen = "[/DeviceN[/A/B/C]/DeviceRGB 6 0 R]";
    let untransformed = "/DecodeParms<</ColorTransform 0>>";
    for (label, space, entries, jpeg) in [
        (
            "unmarked, through a DeviceN",
            devicen,
            untransformed,
            &unmarked[..],
        ),
        (
            "unmarked, in DeviceRGB",
            "/DeviceRGB",
            untransformed,
            &unmarked[..],
        ),
        (
            "marked, whatever /ColorTransform says",
            devicen,
            "/DecodeParms<</ColorTransform 1>>",
            &marked[..],
        ),
        ("marked, in DeviceRGB", "/DeviceRGB", "", &marked[..]),
    ] {
        let page = identity_jpeg_page(8, space, entries, 3, jpeg);
        assert!(
            near(px(&page, 150, 742), stored),
            "{label}: {:?}",
            px(&page, 150, 742)
        );
        assert!(page.gaps.is_empty(), "{label}: {:?}", page.gaps);
    }
}

/// The color the samples 191, 64, 204 are once turned back from YCbCr.
const TURNED_BACK: [u8; 3] = [255, 159, 78];

#[test]
fn a_jpeg_marked_ycbcr_is_turned_back_though_its_ids_spell_rgb() {
    let rgb_ids_marked_ycbcr = include_bytes!("fixtures/solid_8x8_rgb_ids_marked_ycbcr.jpg");
    for space in ["/DeviceRGB", "[/DeviceN[/A/B/C]/DeviceRGB 6 0 R]"] {
        let page = identity_jpeg_page(8, space, "", 3, rgb_ids_marked_ycbcr);
        assert!(
            near(px(&page, 150, 742), TURNED_BACK),
            "{space}: {:?}",
            px(&page, 150, 742)
        );
        assert!(page.gaps.is_empty(), "{space}: {:?}", page.gaps);
    }
}

#[test]
fn a_jpeg_whose_markers_cannot_be_followed_to_its_scan_is_counted() {
    let ycck = include_bytes!("fixtures/halves_ycck_16x8.jpg");
    let junk_after_start = [&ycck[..2], &[0], &ycck[2..]].concat();
    for space in ["/DeviceCMYK", "[/DeviceN[/A/B/C/D]/DeviceCMYK 6 0 R]"] {
        let page = identity_jpeg_page(16, space, "", 4, &junk_after_start);
        assert_eq!(page.gaps.images, 1, "{space}: {:?}", page.gaps);
        assert!(near(px(&page, 150, 742), WHITE), "{space}");
    }
}

#[test]
fn a_jpeg_is_read_by_the_last_of_its_adobe_markers() {
    let untransformed_marker = [
        0xFF, 0xEE, 0x00, 0x0E, b'A', b'd', b'o', b'b', b'e', 0x00, 0x64, 0x00, 0x00, 0x00, 0x00,
        0x00,
    ];
    let rgb_ids_marked_ycbcr = include_bytes!("fixtures/solid_8x8_rgb_ids_marked_ycbcr.jpg");
    let marked_untransformed_then_ycbcr = [
        &rgb_ids_marked_ycbcr[..2],
        &untransformed_marker,
        &rgb_ids_marked_ycbcr[2..],
    ]
    .concat();
    for space in ["/DeviceRGB", "[/DeviceN[/A/B/C]/DeviceRGB 6 0 R]"] {
        let page = identity_jpeg_page(8, space, "", 3, &marked_untransformed_then_ycbcr);
        assert!(
            near(px(&page, 150, 742), TURNED_BACK),
            "{space}: {:?}",
            px(&page, 150, 742)
        );
        assert!(page.gaps.is_empty(), "{space}: {:?}", page.gaps);
    }
}

#[test]
fn an_adobe_marker_past_a_short_app0_is_read() {
    let marked = include_bytes!("fixtures/solid_untransformed_8x8.jpg");
    let after_marker = 4 + usize::from(u16::from_be_bytes([marked[4], marked[5]]));
    let short_app0_then_ycbcr_marker = [
        0xFF, 0xE0, 0x00, 0x06, 0x00, 0x00, 0x00, 0x00, 0xFF, 0xEE, 0x00, 0x0E, b'A', b'd', b'o',
        b'b', b'e', 0x00, 0x64, 0x00, 0x00, 0x00, 0x00, 0x01,
    ];
    let marked_again_past_a_short_app0 = [
        &marked[..after_marker],
        &short_app0_then_ycbcr_marker,
        &marked[after_marker..],
    ]
    .concat();
    for space in ["/DeviceRGB", "[/DeviceN[/A/B/C]/DeviceRGB 6 0 R]"] {
        let page = identity_jpeg_page(8, space, "", 3, &marked_again_past_a_short_app0);
        assert!(
            near(px(&page, 150, 742), TURNED_BACK),
            "{space}: {:?}",
            px(&page, 150, 742)
        );
        assert!(page.gaps.is_empty(), "{space}: {:?}", page.gaps);
    }
}

/// A JFIF marker says YCbCr, and the Adobe marker beside it is the one a PDF goes by.
#[test]
fn a_jpeg_marked_untransformed_is_drawn_as_stored_though_it_is_jfif() {
    let marked = include_bytes!("fixtures/solid_untransformed_8x8.jpg");
    let jfif = [
        0xFF, 0xE0, 0x00, 0x10, b'J', b'F', b'I', b'F', 0x00, 0x01, 0x01, 0x00, 0x00, 0x01, 0x00,
        0x01, 0x00, 0x00,
    ];
    let both = [&marked[..2], &jfif, &marked[2..]].concat();
    for space in ["/DeviceRGB", "[/DeviceN[/A/B/C]/DeviceRGB 6 0 R]"] {
        let page = identity_jpeg_page(8, space, "", 3, &both);
        assert!(
            near(px(&page, 150, 742), [191, 64, 204]),
            "{space}: {:?}",
            px(&page, 150, 742)
        );
        assert!(page.gaps.is_empty(), "{space}: {:?}", page.gaps);
    }
}

#[test]
fn a_jpeg_with_an_adobe_marker_after_its_first_scan_is_counted() {
    let stored = [191, 64, 204];
    let progressive = include_bytes!("fixtures/solid_untransformed_8x8_progressive.jpg");
    let second_scan = progressive
        .windows(2)
        .enumerate()
        .filter(|(_, pair)| pair == &[0xFF, 0xDA])
        .nth(1)
        .map(|(at, _)| at)
        .unwrap();
    let ycbcr_marker = [
        0xFF, 0xEE, 0x00, 0x0E, b'A', b'd', b'o', b'b', b'e', 0x00, 0x64, 0x00, 0x00, 0x00, 0x00,
        0x01,
    ];
    let marked_again_after_the_first_scan = [
        &progressive[..second_scan],
        &ycbcr_marker,
        &progressive[second_scan..],
    ]
    .concat();
    for space in ["/DeviceRGB", "[/DeviceN[/A/B/C]/DeviceRGB 6 0 R]"] {
        let marked_once = identity_jpeg_page(8, space, "", 3, progressive);
        assert!(
            near(px(&marked_once, 150, 742), stored),
            "{space}: {:?}",
            px(&marked_once, 150, 742)
        );
        assert!(
            marked_once.gaps.is_empty(),
            "{space}: {:?}",
            marked_once.gaps
        );
        let page = identity_jpeg_page(8, space, "", 3, &marked_again_after_the_first_scan);
        assert_eq!(page.gaps.images, 1, "{space}: {:?}", page.gaps);
        assert!(near(px(&page, 150, 742), WHITE), "{space}");
    }
}

#[test]
fn a_four_component_jpeg_its_encoder_transformed_is_counted_in_a_devicen_space() {
    let draw = |entries: &str| {
        identity_jpeg_page(
            16,
            "[/DeviceN[/A/B/C/D]/DeviceCMYK 6 0 R]",
            entries,
            4,
            include_bytes!("fixtures/halves_white_cyan_16x8_cmyk_no_marker.jpg"),
        )
    };
    assert!(draw("").gaps.is_empty(), "{:?}", draw("").gaps);
    let transformed = draw("/DecodeParms<</ColorTransform 1>>");
    assert_eq!(transformed.gaps.images, 1, "{:?}", transformed.gaps);
}

#[test]
fn an_image_whose_transform_fails_for_a_value_its_samples_can_take_is_counted() {
    let image = stream_object(
        "<</Type/XObject/Subtype/Image/Width 2/Height 1/ColorSpace[/Separation/X/DeviceGray 6 0 R]\
          /BitsPerComponent 8/Length 2>>",
        &[0, 0],
    );
    let program = b"{ dup 0.5 gt { pop } if }";
    let transform = stream_object(
        &format!(
            "<</FunctionType 4/Domain[0 1]/Range[0 1]/Length {}>>",
            program.len()
        ),
        program,
    );
    let page = render(
        &page_pdf_with_xobjects(
            A4,
            b"q 200 0 0 100 50 50 cm /J Do Q",
            vec![("J", image), ("T", transform)],
        ),
        &PT,
    );
    assert_eq!(page.gaps.images, 1, "{:?}", page.gaps);
}

#[test]
fn an_image_whose_soft_mask_does_not_convert_is_counted_and_not_painted_unmasked() {
    let black = stream_object(
        "<</Type/XObject/Subtype/Image/Width 2/Height 1/ColorSpace/DeviceGray\
          /BitsPerComponent 8/SMask 6 0 R/Length 2>>",
        &[0, 0],
    );
    let transparent_mask = stream_object(
        "<</Type/XObject/Subtype/Image/Width 2/Height 1/ColorSpace[/Separation/X/DeviceGray 7 0 R]\
          /BitsPerComponent 8/Length 2>>",
        &[0, 0],
    );
    let fails_past_one_half = b"{ dup 0.5 gt { pop } if }";
    let transform = stream_object(
        &format!(
            "<</FunctionType 4/Domain[0 1]/Range[0 1]/Length {}>>",
            fails_past_one_half.len()
        ),
        fails_past_one_half,
    );
    let page = render(
        &page_pdf_with_xobjects(
            A4,
            b"q 200 0 0 100 50 50 cm /J Do Q",
            vec![("J", black), ("M", transparent_mask), ("T", transform)],
        ),
        &PT,
    );
    assert_eq!(page.gaps.images, 1, "{:?}", page.gaps);
    assert!(
        near(px(&page, 150, 742), WHITE),
        "{:?}",
        px(&page, 150, 742)
    );
}

/// A page whose `/S0` color space is `space`, `objects` being objects 5 on, painting `content`.
fn space_page(space: &str, objects: Vec<Vec<u8>>, content: &[u8]) -> RasteredPage {
    let mut pdf = vec![
        b"<</Type/Catalog/Pages 2 0 R>>".to_vec(),
        b"<</Type/Pages/Kids[3 0 R]/Count 1>>".to_vec(),
        format!(
            "<</Type/Page/Parent 2 0 R{A4}/Resources<</ColorSpace<</S0 {space}>>\
             /Font<</F1<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>>>>>/Contents 4 0 R>>"
        )
        .into_bytes(),
        stream_object(&format!("<</Length {}>>", content.len()), content),
    ];
    pdf.extend(objects);
    render(&assemble(pdf), &PT)
}

/// A page whose `/S0` color space is `space` with the calculator function `program` (object 5)
/// as its tint transform, painting `content`.
fn calculator_page(
    space: &str,
    domain: &str,
    range: &str,
    program: &str,
    content: &[u8],
) -> RasteredPage {
    space_page(
        space,
        vec![stream_object(
            &format!(
                "<</FunctionType 4/Domain {domain}/Range {range}/Length {}>>",
                program.len()
            ),
            program.as_bytes(),
        )],
        content,
    )
}

#[test]
fn a_devicen_of_several_colorants_runs_its_calculator_transform() {
    // Two tints in, an RGB color out: red is the first tint, green the second, blue none.
    let page = calculator_page(
        "[/DeviceN[/A/B]/DeviceRGB 5 0 R]",
        "[0 1 0 1]",
        "[0 1 0 1 0 1]",
        "{ 0 }",
        b"/S0 cs 1 0.5 scn 100 100 100 100 re f",
    );
    assert!(
        near(px(&page, 150, 842 - 150), [255, 128, 0]),
        "{:?}",
        px(&page, 150, 692)
    );
    assert!(page.gaps.is_empty(), "{:?}", page.gaps);
}

#[test]
fn a_one_colorant_devicen_with_a_calculator_transform_reads_as_its_ink() {
    // The tint becomes the K of CMYK: no tint is white, full tint the press black.
    let program = "{ 0 exch 0 exch 0 exch }";
    let page = calculator_page(
        "[/DeviceN[/Black]/DeviceCMYK 5 0 R]",
        "[0 1]",
        "[0 1 0 1 0 1 0 1]",
        program,
        b"/S0 cs 0 scn 100 100 100 100 re f 1 scn 300 100 100 100 re f",
    );
    let at = |x: u32, y: u32| px(&page, x, 842 - y);
    assert!(near(at(150, 150), WHITE), "{:?}", at(150, 150));
    assert!(near(at(350, 150), [35, 31, 32]), "{:?}", at(350, 150));
}

const LAB_D50: &str = "[/Lab<</WhitePoint[0.9642 1 0.8249]>>]";

/// Lab (75, -50, 60) in sRGB.
const LAB_GREEN: [u8; 3] = [105, 207, 59];

fn only_colors(colors: u32) -> RasterGaps {
    RasterGaps {
        colors,
        ..RasterGaps::default()
    }
}

#[test]
fn a_lab_color_is_converted_to_srgb() {
    let page = space_page(
        LAB_D50,
        vec![],
        b"/S0 cs 75 -50 60 sc 100 100 100 100 re f 50 0 0 sc 300 100 100 100 re f \
          90 0 0 sc 500 100 50 50 re f",
    );
    let at = |x: u32, y: u32| px(&page, x, 842 - y);
    assert!(near(at(150, 150), LAB_GREEN), "{:?}", at(150, 150));
    assert!(near(at(350, 150), [119; 3]), "{:?}", at(350, 150));
    assert!(near(at(520, 120), [226; 3]), "{:?}", at(520, 120));
    assert!(page.gaps.is_empty(), "{:?}", page.gaps);
}

#[test]
fn a_lab_color_is_converted_from_the_white_point_the_space_declares() {
    let page = space_page(
        "[/Lab<</WhitePoint[0.95047 1 1.08883]>>]",
        vec![],
        b"/S0 cs 75 -50 60 sc 100 100 100 100 re f 100 0 0 sc 300 100 100 100 re f",
    );
    let at = |x: u32, y: u32| px(&page, x, 842 - y);
    assert!(near(at(150, 150), [119, 206, 63]), "{:?}", at(150, 150));
    assert!(near(at(350, 150), WHITE), "{:?}", at(350, 150));
}

#[test]
fn a_lab_color_is_clamped_to_its_ranges() {
    let wide = space_page(
        LAB_D50,
        vec![],
        b"/S0 cs 75 -300 300 sc 100 100 100 100 re f 75 -100 100 sc 300 100 100 100 re f",
    );
    assert!(
        near(px(&wide, 150, 692), [0, 223, 0]),
        "{:?}",
        px(&wide, 150, 692)
    );
    assert_eq!(px(&wide, 150, 692), px(&wide, 350, 692));
    let narrow = space_page(
        "[/Lab<</WhitePoint[0.9642 1 0.8249]/Range[-50 50 -50 50]>>]",
        vec![],
        b"/S0 cs 75 -200 200 sc 100 100 100 100 re f 150 0 0 sc 300 100 100 100 re f",
    );
    assert!(
        near(px(&narrow, 150, 692), [100, 207, 84]),
        "{:?}",
        px(&narrow, 150, 692)
    );
    assert!(
        near(px(&narrow, 350, 692), WHITE),
        "{:?}",
        px(&narrow, 350, 692)
    );
}

#[test]
fn a_lab_stroke_color_space_starts_black() {
    let page = space_page(LAB_D50, vec![], b"/S0 CS 20 w 300 100 m 400 100 l S");
    assert!(near(px(&page, 350, 842 - 100), [0, 0, 0]));
    assert!(page.gaps.is_empty(), "{:?}", page.gaps);
}

#[test]
fn a_separation_with_a_lab_alternate_converts_through_its_transform() {
    let space = "[/Separation/Pantone[/Lab<</WhitePoint[0.9642 1 0.8249]>>]\
                 <</FunctionType 2/Domain[0 1]/C0[100 0 0]/C1[75 -50 60]/N 1>>]";
    let page = space_page(
        space,
        vec![],
        b"/S0 cs 1 scn 100 100 100 100 re f 0.5 scn 300 100 100 100 re f 0 scn 500 100 50 50 re f",
    );
    let at = |x: u32, y: u32| px(&page, x, 842 - y);
    assert!(near(at(150, 150), LAB_GREEN), "full {:?}", at(150, 150));
    assert!(
        near(at(350, 150), [186, 232, 160]),
        "half {:?}",
        at(350, 150)
    );
    assert!(near(at(520, 120), WHITE), "none {:?}", at(520, 120));
    assert!(page.gaps.is_empty(), "{:?}", page.gaps);
}

#[test]
fn an_indexed_space_with_a_lab_base_scales_its_palette_onto_the_lab_ranges() {
    let space = "[/Indexed[/Lab<</WhitePoint[0.9642 1 0.8249]>>] 1 <FF8080BF40CC>]";
    let page = space_page(
        space,
        vec![],
        b"/S0 cs 1 sc 100 100 100 100 re f 0 sc 300 100 100 100 re f",
    );
    let at = |x: u32, y: u32| px(&page, x, 842 - y);
    assert!(near(at(150, 150), LAB_GREEN), "{:?}", at(150, 150));
    assert!(near(at(350, 150), WHITE), "{:?}", at(350, 150));
    assert!(page.gaps.is_empty(), "{:?}", page.gaps);
}

#[test]
fn a_lab_image_is_converted_with_the_default_decode() {
    let image = stream_object(
        "<</Type/XObject/Subtype/Image/Width 2/Height 1\
          /ColorSpace[/Lab<</WhitePoint[0.9642 1 0.8249]>>]/BitsPerComponent 8/Length 6>>",
        &[191, 64, 204, 255, 128, 128],
    );
    let page = render(
        &page_pdf_with_xobjects(A4, b"q 200 0 0 100 50 50 cm /J Do Q", vec![("J", image)]),
        &PT,
    );
    assert!(
        near(px(&page, 70, 742), LAB_GREEN),
        "{:?}",
        px(&page, 70, 742)
    );
    assert!(
        near(px(&page, 230, 742), WHITE),
        "{:?}",
        px(&page, 230, 742)
    );
    assert!(page.gaps.is_empty(), "{:?}", page.gaps);
}

#[test]
fn a_form_names_the_color_spaces_of_its_own_resources() {
    let form_content = b"/S0 cs 1 scn 300 100 100 100 re f";
    let form = stream_object(
        &format!(
            "<</Type/XObject/Subtype/Form/BBox[0 0 595 842]/Resources<</ColorSpace<</S0 \
              [/Separation/X/DeviceRGB<</FunctionType 2/Domain[0 1]/C0[1 1 1]/C1[1 0 0]/N 1>>]\
              >>>>/Length {}>>",
            form_content.len()
        ),
        form_content,
    );
    let content = b"/S0 cs 75 -50 60 sc 100 100 100 100 re f /Fm Do";
    let page = render(
        &assemble(vec![
            b"<</Type/Catalog/Pages 2 0 R>>".to_vec(),
            b"<</Type/Pages/Kids[3 0 R]/Count 1>>".to_vec(),
            format!(
                "<</Type/Page/Parent 2 0 R{A4}/Resources<</ColorSpace<</S0 {LAB_D50}>>\
                 /XObject<</Fm 5 0 R>>>>/Contents 4 0 R>>"
            )
            .into_bytes(),
            stream_object(&format!("<</Length {}>>", content.len()), content),
            form,
        ]),
        &PT,
    );
    let at = |x: u32, y: u32| px(&page, x, 842 - y);
    assert!(near(at(150, 150), LAB_GREEN), "{:?}", at(150, 150));
    assert!(near(at(350, 150), RED), "{:?}", at(350, 150));
    assert!(page.gaps.is_empty(), "{:?}", page.gaps);
}

#[test]
fn a_shading_in_a_lab_space_is_converted_to_srgb() {
    let shading = format!(
        "<</ShadingType 2/ColorSpace{LAB_D50}/Coords[0 0 595 0]\
          /Function<</FunctionType 2/Domain[0 1]/C0[100 0 0]/C1[75 -50 60]/N 1>>\
          /Extend[true true]>>"
    );
    let page = render(&page_pdf(&with_shading(&shading), A4, b"/Sh sh"), &PT);
    assert!(near(px(&page, 2, 400), WHITE), "{:?}", px(&page, 2, 400));
    assert!(
        near(px(&page, 592, 400), LAB_GREEN),
        "{:?}",
        px(&page, 592, 400)
    );
    assert!(page.gaps.is_empty(), "{:?}", page.gaps);
}

#[cfg(feature = "standard-fonts")]
#[test]
fn text_over_a_light_lab_background_stays_legible() {
    let content = [
        b"/S0 cs 90 0 0 sc 50 650 300 100 re f 0 g ".as_slice(),
        HELLO_HELVETICA,
    ]
    .concat();
    let page = space_page(LAB_D50, vec![], &content);
    assert!(
        near(px(&page, 60, 102), [226; 3]),
        "{:?}",
        px(&page, 60, 102)
    );
    assert!(inked(&page, 72, 175, 842 - 732, 842 - 700));
    assert!(page.gaps.is_empty(), "{:?}", page.gaps);
}

/// A DeviceN of two colorants into RGB through a sampled function of two inputs (object 5) with
/// the dictionary `entries` besides, the first input varying fastest: white, red, green, black
/// at the corners.
fn corner_page(entries: &str, content: &[u8]) -> RasteredPage {
    let samples = [255, 255, 255, 255, 0, 0, 0, 255, 0, 0, 0, 0];
    space_page(
        "[/DeviceN[/A/B]/DeviceRGB 5 0 R]",
        vec![stream_object(
            &format!(
                "<</FunctionType 0/Domain[0 1 0 1]/Range[0 1 0 1 0 1]/Size[2 2]/BitsPerSample 8\
                  {entries}/Length 12>>"
            ),
            &samples,
        )],
        content,
    )
}

#[test]
fn a_devicen_with_a_sampled_transform_of_several_inputs_is_converted() {
    let page = corner_page(
        "",
        b"/S0 cs 1 0 scn 100 100 100 100 re f 0 1 scn 300 100 100 100 re f \
          0.5 0.5 scn 500 100 50 50 re f 1 1 scn 100 300 100 100 re f",
    );
    let at = |x: u32, y: u32| px(&page, x, 842 - y);
    assert!(near(at(150, 150), RED), "first {:?}", at(150, 150));
    assert!(near(at(350, 150), [0, 255, 0]), "second {:?}", at(350, 150));
    assert!(
        near(at(520, 120), [128, 128, 64]),
        "both {:?}",
        at(520, 120)
    );
    assert!(near(at(150, 350), [0, 0, 0]), "corner {:?}", at(150, 350));
    assert!(page.gaps.is_empty(), "{:?}", page.gaps);
}

#[test]
fn a_sampled_transform_applies_its_encode_and_decode() {
    let content = b"/S0 cs 1 0 scn 100 100 100 100 re f 0 1 scn 300 100 100 100 re f";
    let encoded = corner_page("/Encode[1 0 0 1]", content);
    assert!(
        near(px(&encoded, 150, 692), WHITE),
        "{:?}",
        px(&encoded, 150, 692)
    );
    assert!(
        near(px(&encoded, 350, 692), [0, 0, 0]),
        "{:?}",
        px(&encoded, 350, 692)
    );
    let inverted = corner_page("/Decode[1 0 1 0 1 0]", content);
    assert!(
        near(px(&inverted, 150, 692), [0, 255, 255]),
        "{:?}",
        px(&inverted, 150, 692)
    );
    assert!(
        near(px(&inverted, 350, 692), [255, 0, 255]),
        "{:?}",
        px(&inverted, 350, 692)
    );
}

#[test]
fn a_sampled_transform_clips_its_outputs_to_its_range() {
    let page = space_page(
        &format!("[/DeviceN[/A/B]{LAB_D50} 5 0 R]"),
        vec![stream_object(
            "<</FunctionType 0/Domain[0 1 0 1]/Range[90 100 0 0 0 0]/Decode[0 100 0 0 0 0]\
              /Size[2 2]/BitsPerSample 8/Length 12>>",
            &[0; 12],
        )],
        b"/S0 cs 0.5 0.5 scn 100 100 100 100 re f",
    );
    assert!(
        near(px(&page, 150, 692), [226; 3]),
        "{:?}",
        px(&page, 150, 692)
    );
    assert!(page.gaps.is_empty(), "{:?}", page.gaps);
}

/// A DeviceN of two colorants into gray through a sampled function of `side` x `side` samples,
/// all one half.
fn table_page(side: usize) -> RasteredPage {
    let samples = vec![128u8; side * side];
    space_page(
        "[/DeviceN[/A/B]/DeviceGray 5 0 R]",
        vec![stream_object(
            &format!(
                "<</FunctionType 0/Domain[0 1 0 1]/Range[0 1]/Size[{side} {side}]\
                  /BitsPerSample 8/Length {}>>",
                samples.len()
            ),
            &samples,
        )],
        b"/S0 cs 0.5 0.5 scn 100 100 100 100 re f",
    )
}

#[test]
fn a_sampled_transform_is_read_up_to_a_million_samples() {
    let page = table_page(1024);
    assert!(
        near(px(&page, 150, 692), [128; 3]),
        "{:?}",
        px(&page, 150, 692)
    );
    assert!(page.gaps.is_empty(), "{:?}", page.gaps);
    assert_eq!(table_page(1025).gaps, only_colors(1));
}

#[test]
fn a_sampled_transform_is_decoded_no_further_than_its_table() {
    let lzw_codes_0_85_170_255_then_unassigned_511 = [0, 21, 85, 79, 255, 248];
    let page = space_page(
        "[/DeviceN[/A/B]/DeviceGray 5 0 R]",
        vec![stream_object(
            "<</FunctionType 0/Domain[0 1 0 1]/Range[0 1]/Size[2 2]/BitsPerSample 8\
              /Filter/LZWDecode/Length 6>>",
            &lzw_codes_0_85_170_255_then_unassigned_511,
        )],
        b"/S0 cs 1 0 scn 100 100 100 100 re f",
    );
    assert!(
        near(px(&page, 150, 692), [85; 3]),
        "{:?}",
        px(&page, 150, 692)
    );
    assert!(page.gaps.is_empty(), "{:?}", page.gaps);
}

#[test]
fn a_sampled_transform_s_table_is_read_across_a_partial_predictor_row() {
    let lzw_rows_10_10_10_10_and_20_10_10_10 = [5, 2, 129, 64, 160, 160, 40, 20, 10, 128, 128];
    let page = space_page(
        "[/Separation/X/DeviceGray 5 0 R]",
        vec![stream_object(
            "<</FunctionType 0/Domain[0 1]/Range[0 1]/Size[6]/BitsPerSample 8/Filter/LZWDecode\
              /DecodeParms<</Predictor 2/Columns 4>>/Length 11>>",
            &lzw_rows_10_10_10_10_and_20_10_10_10,
        )],
        b"/S0 cs 1 scn 100 100 100 100 re f",
    );
    assert!(
        near(px(&page, 150, 692), [30; 3]),
        "{:?}",
        px(&page, 150, 692)
    );
}

#[test]
fn a_sampled_transform_of_several_inputs_and_cubic_order_is_counted() {
    let sampled = |inputs: &str, size: &str, samples: &[u8]| {
        stream_object(
            &format!(
                "<</FunctionType 0/Domain[{inputs}]/Range[0 1]/Size[{size}]/BitsPerSample 8\
                  /Order 3/Length {}>>",
                samples.len()
            ),
            samples,
        )
    };
    let two_inputs = space_page(
        "[/DeviceN[/A/B]/DeviceGray 5 0 R]",
        vec![sampled("0 1 0 1", "2 2", &[0, 0, 255, 0])],
        b"/S0 cs 0.5 0.5 scn 100 100 100 100 re f",
    );
    assert_eq!(two_inputs.gaps, only_colors(1));
    let one_input = space_page(
        "[/Separation/X/DeviceGray 5 0 R]",
        vec![sampled("0 1", "2", &[0, 255])],
        b"/S0 cs 0.5 scn 100 100 100 100 re f",
    );
    assert!(one_input.gaps.is_empty(), "{:?}", one_input.gaps);
    assert!(
        near(px(&one_input, 150, 692), [128; 3]),
        "{:?}",
        px(&one_input, 150, 692)
    );
}

#[test]
fn a_sampled_transform_spreads_its_inputs_over_the_whole_table_by_default() {
    let samples: Vec<u8> = (0..9).map(|i| i * 20).collect();
    let page = space_page(
        "[/DeviceN[/A/B]/DeviceGray 5 0 R]",
        vec![stream_object(
            "<</FunctionType 0/Domain[0 1 0 1]/Range[0 1]/Size[3 3]/BitsPerSample 8/Length 9>>",
            &samples,
        )],
        b"/S0 cs 0.5 0.5 scn 100 100 100 100 re f 1 0 scn 300 100 100 100 re f \
          0 1 scn 500 100 50 50 re f",
    );
    let at = |x: u32, y: u32| px(&page, x, 842 - y);
    assert!(near(at(150, 150), [80; 3]), "middle {:?}", at(150, 150));
    assert!(near(at(350, 150), [40; 3]), "first {:?}", at(350, 150));
    assert!(near(at(520, 120), [120; 3]), "second {:?}", at(520, 120));
}

/// A DeviceN of `inputs` colorants into gray through a sampled function whose corner `i` holds
/// `i.count_ones() * (255 / inputs)`, every tint at one half.
fn halves_page(inputs: usize) -> RasteredPage {
    let names: String = (0..inputs).map(|i| format!("/C{i}")).collect();
    let samples: Vec<u8> = (0..1usize << inputs)
        .map(|i| (i.count_ones() as usize * (255 / inputs)) as u8)
        .collect();
    space_page(
        &format!("[/DeviceN[{names}]/DeviceGray 5 0 R]"),
        vec![stream_object(
            &format!(
                "<</FunctionType 0/Domain[{}]/Range[0 1]/Size[{}]/BitsPerSample 8/Length {}>>",
                "0 1 ".repeat(inputs),
                "2 ".repeat(inputs),
                samples.len()
            ),
            &samples,
        )],
        format!("/S0 cs {}scn 100 100 100 100 re f", "0.5 ".repeat(inputs)).as_bytes(),
    )
}

#[test]
fn a_sampled_transform_reads_up_to_eight_inputs() {
    let page = halves_page(8);
    assert!(
        near(px(&page, 150, 692), [124; 3]),
        "{:?}",
        px(&page, 150, 692)
    );
    assert!(page.gaps.is_empty(), "{:?}", page.gaps);
    assert_eq!(halves_page(9).gaps, only_colors(1));
}

#[test]
fn a_color_in_a_space_that_does_not_convert_is_counted_and_painted_dark() {
    let sampled = |dict: &str| {
        stream_object(
            &format!("<</FunctionType 0{dict}/Range[0 1 0 1 0 1]/BitsPerSample 8/Length 12>>"),
            &[0; 12],
        )
    };
    let devicen = "[/DeviceN[/A/B]/DeviceRGB 5 0 R]";
    let cases: Vec<(&str, &str, &str, Vec<Vec<u8>>)> = vec![
        ("no such resource", LAB_D50, "Nope", vec![]),
        (
            "a transform that does not read",
            "[/DeviceN[/A/B]/DeviceRGB<</FunctionType 9>>]",
            "S0",
            vec![],
        ),
        (
            "a transform of one input for two colorants",
            "[/DeviceN[/A/B]/DeviceGray<</FunctionType 2/Domain[0 1]/C0[1]/C1[0]/N 1>>]",
            "S0",
            vec![],
        ),
        (
            "an alternate that is no space",
            "[/Separation/X/Nonsense<</FunctionType 2/Domain[0 1]/C0[0]/C1[1]/N 1>>]",
            "S0",
            vec![],
        ),
        (
            "an ICC profile of two channels",
            "[/ICCBased 5 0 R]",
            "S0",
            vec![stream_object("<</N 2/Length 0>>", b"")],
        ),
        ("Lab without a white point", "[/Lab<<>>]", "S0", vec![]),
        (
            "Lab with a white point of zero",
            "[/Lab<</WhitePoint[0 1 1]>>]",
            "S0",
            vec![],
        ),
        (
            "a sampled transform with a size for one input only",
            devicen,
            "S0",
            vec![sampled("/Domain[0 1 0 1]/Size[2]")],
        ),
        (
            "a sampled transform with a size of zero",
            devicen,
            "S0",
            vec![sampled("/Domain[0 1 0 1]/Size[2 0]")],
        ),
        (
            "a sampled transform with more samples than a count holds",
            devicen,
            "S0",
            vec![sampled("/Domain[0 1 0 1]/Size[4294967296 4294967296]")],
        ),
    ];
    for (label, space, name, objects) in cases {
        let content = format!("/{name} cs 1 1 scn 100 100 100 100 re f");
        let page = space_page(space, objects, content.as_bytes());
        assert_eq!(page.gaps, only_colors(1), "{label}");
        assert!(
            near(px(&page, 150, 692), [0, 0, 0]),
            "{label} {:?}",
            px(&page, 150, 692)
        );
    }
    let initial = space_page(
        LAB_D50,
        vec![],
        b"/Nope cs /Nope CS 100 100 100 100 re f 20 w 300 100 m 400 100 l S",
    );
    assert_eq!(initial.gaps, only_colors(2));
    assert!(near(px(&initial, 150, 692), [0, 0, 0]));
    assert!(near(px(&initial, 350, 742), [0, 0, 0]));
    let shade = |tints: &str| {
        let content = format!("/Nope cs {tints} scn 100 100 100 100 re f");
        px(&space_page(LAB_D50, vec![], content.as_bytes()), 150, 692)
    };
    assert!(
        near(shade("0.25 0.75"), [64; 3]),
        "{:?}",
        shade("0.25 0.75")
    );
    assert!(
        near(shade("0.75 0.25"), [64; 3]),
        "{:?}",
        shade("0.75 0.25")
    );
    assert!(near(shade("7 0"), [0; 3]), "{:?}", shade("7 0"));
}

#[test]
fn a_color_that_does_not_convert_in_a_pattern_cell_is_counted() {
    let page = render(
        &tiling_pdf(
            "/PaintType 1/BBox[0 0 10 10]/XStep 10/YStep 10/Resources<<>>",
            b"/Nope cs 1 scn 0 0 5 5 re f",
            b"/Pattern cs /P0 scn 100 100 200 200 re f",
        ),
        &PT,
    );
    assert_eq!(page.gaps, only_colors(1));
}

#[test]
fn a_pattern_counts_a_color_that_does_not_convert_only_when_it_paints_in_it() {
    let gaps = |paint_type: u8, set: &str| {
        let entries =
            format!("/PaintType {paint_type}/BBox[0 0 10 10]/XStep 20/YStep 20/Resources<<>>");
        let content = format!("/CS1 cs {set} 100 100 200 200 re f");
        render(
            &tiling_pdf(&entries, b"0 0 10 10 re f", content.as_bytes()),
            &PT,
        )
        .gaps
    };
    assert_eq!(gaps(2, "1 /P0 scn"), only_colors(1));
    assert_eq!(gaps(1, "1 /P0 scn"), only_colors(0));
    assert_eq!(gaps(1, "/P0 scn"), only_colors(0));
    assert_eq!(
        gaps(1, ""),
        RasterGaps {
            shadings: 1,
            ..RasterGaps::default()
        }
    );
}

#[test]
fn an_uncolored_pattern_in_a_pattern_space_without_a_base_it_reads_is_counted() {
    let gaps = |paint_type: u8, set: &str| {
        let entries =
            format!("/PaintType {paint_type}/BBox[0 0 10 10]/XStep 20/YStep 20/Resources<<>>");
        let content = format!("{set} 100 100 200 200 re f");
        render(
            &tiling_pdf(&entries, b"0 0 10 10 re f", content.as_bytes()),
            &PT,
        )
        .gaps
    };
    assert_eq!(gaps(2, "/CS2 cs 1 1 /P0 scn"), only_colors(1));
    assert_eq!(gaps(2, "/Pattern cs /P0 scn"), only_colors(1));
    assert_eq!(gaps(1, "/CS2 cs /P0 scn"), only_colors(0));
    assert_eq!(gaps(1, "/Pattern cs /P0 scn"), only_colors(0));
}

#[test]
fn a_color_that_fails_to_evaluate_is_counted_and_does_not_keep_the_one_before() {
    let one_output_for_rgb =
        "[/Separation/X/DeviceRGB<</FunctionType 2/Domain[0 1]/C0[1]/C1[0]/N 1>>]";
    let page = space_page(
        one_output_for_rgb,
        vec![],
        b"1 0 0 rg /S0 cs 1 scn 100 100 100 100 re f",
    );
    assert_eq!(page.gaps, only_colors(1));
    assert!(
        near(px(&page, 150, 692), [0, 0, 0]),
        "{:?}",
        px(&page, 150, 692)
    );
}

#[test]
fn a_color_that_does_not_convert_is_counted_where_it_paints_and_nowhere_else() {
    let gaps = |content: &str| space_page(LAB_D50, vec![], content.as_bytes()).gaps;
    let set = "/Nope cs /Nope CS 1 scn 1 SCN";
    let square = "100 100 50 50 re";
    assert_eq!(gaps(&format!("{set} {square} f")), only_colors(1));
    assert_eq!(gaps(&format!("{set} {square} S")), only_colors(1));
    assert_eq!(gaps(&format!("{set} {square} B")), only_colors(2));
    assert_eq!(gaps(&format!("{set} {square} n")), only_colors(0));
    assert_eq!(gaps(&format!("{square} B")), only_colors(0));
    assert_eq!(
        gaps(&format!("q {set} Q 0 0 1 rg {square} f")),
        only_colors(0)
    );
    assert_eq!(
        gaps(&format!("{set} 0 1 0 rg 0 0 1 RG {square} B")),
        only_colors(0)
    );
}

#[cfg(feature = "standard-fonts")]
#[test]
fn text_in_a_color_that_does_not_convert_is_counted_once_per_run() {
    let show = |content: &str| {
        space_page(
            LAB_D50,
            vec![],
            format!("/Nope cs /Nope CS 1 scn 1 SCN BT /F1 40 Tf 72 700 Td {content} ET").as_bytes(),
        )
    };
    let page = show("(Hello) Tj");
    assert_eq!(page.gaps, only_colors(1));
    assert!(inked(&page, 72, 175, 842 - 732, 842 - 700));
    assert_eq!(show("(Hel) Tj (lo) Tj").gaps, only_colors(2));
    let by_mode = |mode: i32, fill_lost: bool, stroke_lost: bool| {
        let fill = if fill_lost { "/Nope cs 1 scn" } else { "0 g" };
        let stroke = if stroke_lost { "/Nope CS 1 SCN" } else { "0 G" };
        let content = format!("{fill} {stroke} BT {mode} Tr /F1 40 Tf 72 700 Td (Hello) Tj ET");
        space_page(LAB_D50, vec![], content.as_bytes()).gaps
    };
    for mode in 0..=7 {
        for (fill_lost, stroke_lost) in [(true, false), (false, true), (true, true)] {
            let fills = [0, 2, 4, 6].contains(&mode) && fill_lost;
            let strokes = [1, 2, 5, 6].contains(&mode) && stroke_lost;
            assert_eq!(
                by_mode(mode, fill_lost, stroke_lost),
                only_colors(u32::from(fills || strokes)),
                "render mode {mode}, fill lost {fill_lost}, stroke lost {stroke_lost}"
            );
        }
    }
}

#[test]
fn a_stencil_mask_in_a_color_that_does_not_convert_is_counted() {
    let mask = stream_object(
        "<</Type/XObject/Subtype/Image/Width 8/Height 1/ImageMask true/BitsPerComponent 1\
          /Length 1>>",
        &[0],
    );
    let gray = stream_object(
        "<</Type/XObject/Subtype/Image/Width 1/Height 1/ColorSpace/DeviceGray\
          /BitsPerComponent 8/Length 1>>",
        &[0x80],
    );
    let draw = |image: &Vec<u8>, color: &[u8]| {
        let content = [color, b" q 100 0 0 50 50 50 cm /J Do Q"].concat();
        render(
            &page_pdf_with_xobjects(A4, &content, vec![("J", image.clone())]),
            &PT,
        )
    };
    assert_eq!(draw(&mask, b"/Nope cs 1 scn").gaps, only_colors(1));
    assert_eq!(draw(&gray, b"/Nope cs 1 scn").gaps, RasterGaps::default());
    assert_eq!(draw(&mask, b"0 g").gaps, RasterGaps::default());
    // A pattern the page does not define leaves the mask unpainted: a shading gap, as it is for
    // a path filled with it -- not a color the renderer failed to convert.
    assert_eq!(
        draw(&mask, b"/Pattern cs /P0 scn").gaps,
        RasterGaps {
            shadings: 1,
            ..RasterGaps::default()
        }
    );
}

#[test]
fn a_color_key_mask_hides_the_pixels_inside_its_ranges() {
    // Two pixels, white and red; every sample of white is in [255 255]: that pixel is not
    // painted and the green under it shows.
    let image = stream_object(
        "<</Type/XObject/Subtype/Image/Width 2/Height 1/ColorSpace/DeviceRGB/BitsPerComponent 8          /Mask[255 255 255 255 255 255]/Length 6>>",
        &[255, 255, 255, 255, 0, 0],
    );
    let page = render(
        &page_pdf_with_xobjects(
            A4,
            b"0 1 0 rg 0 0 595 842 re f q 200 0 0 100 50 50 cm /J Do Q",
            vec![("J", image)],
        ),
        &PT,
    );
    assert!(
        near(px(&page, 70, 842 - 100), [0, 255, 0]),
        "{:?}",
        px(&page, 70, 742)
    );
    assert!(
        near(px(&page, 230, 842 - 100), RED),
        "{:?}",
        px(&page, 230, 742)
    );
}

/// A 16 x 8 fax image, white on the left half and black on the right, as MuPDF renders it:
/// Group 4, and Group 3 one-dimensional with end-of-line codes (both written by libtiff).
const G4_HALVES: &[u8] = &[0x33, 0x17, 0xff, 0xf0, 0x01, 0x00, 0x10];

const G3_HALVES: &[u8] = &[
    0x00, 0x19, 0x8a, 0x00, 0x33, 0x14, 0x00, 0x66, 0x28, 0x00, 0xcc, 0x50, 0x01, 0x98, 0xa0, 0x03,
    0x31, 0x40, 0x06, 0x62, 0x80, 0x0c, 0xc5,
];

/// A page drawing a 16 x 8 fax image over x 100..260, y 100..180.
fn fax_page(entries: &str, data: &[u8]) -> RasteredPage {
    let image = stream_object(
        &format!(
            "<</Type/XObject/Subtype/Image/Width 16/Height 8{entries}\
              /Filter/CCITTFaxDecode/Length {}>>",
            data.len()
        ),
        data,
    );
    render(
        &page_pdf_with_xobjects(
            A4,
            b"1 0 0 rg q 160 0 0 80 100 100 cm /F Do Q",
            vec![("F", image)],
        ),
        &PT,
    )
}

#[test]
fn a_ccitt_image_is_decoded() {
    for (name, entries, data) in [
        (
            "Group 4",
            "/ColorSpace/DeviceGray/BitsPerComponent 1/DecodeParms<</K -1/Columns 16/Rows 8>>",
            G4_HALVES,
        ),
        (
            "Group 3",
            "/ColorSpace/DeviceGray/BitsPerComponent 1\
             /DecodeParms<</K 0/Columns 16/Rows 8/EndOfLine true>>",
            G3_HALVES,
        ),
    ] {
        let page = fax_page(entries, data);
        assert!(near(px(&page, 120, 842 - 140), WHITE), "{name}: left");
        assert!(near(px(&page, 240, 842 - 140), [0, 0, 0]), "{name}: right");
        assert!(page.gaps.is_empty(), "{name}: {:?}", page.gaps);
    }
}

#[test]
fn black_is_1_inverts_a_ccitt_image() {
    let page = fax_page(
        "/ColorSpace/DeviceGray/BitsPerComponent 1\
         /DecodeParms<</K -1/Columns 16/Rows 8/BlackIs1 true>>",
        G4_HALVES,
    );
    assert!(near(px(&page, 120, 842 - 140), [0, 0, 0]));
    assert!(near(px(&page, 240, 842 - 140), WHITE));
}

#[test]
fn a_ccitt_stencil_mask_paints_the_fill_color() {
    // A stencil marks where its samples are 0: the black half, in the fill color (red).
    let page = fax_page(
        "/ImageMask true/DecodeParms<</K -1/Columns 16/Rows 8>>",
        G4_HALVES,
    );
    assert!(near(px(&page, 120, 842 - 140), WHITE));
    assert!(near(px(&page, 240, 842 - 140), RED));
    assert!(page.gaps.is_empty(), "{:?}", page.gaps);
}

#[test]
fn a_ccitt_image_that_does_not_decode_is_reported() {
    let page = fax_page(
        "/ColorSpace/DeviceGray/BitsPerComponent 1/DecodeParms<</K -1/Columns 16/Rows 8>>",
        &[0x00, 0x00, 0x00],
    );
    assert_eq!(page.gaps.images, 1, "{:?}", page.gaps);
}

/// A page that sets the fill alpha to 0.5 (`/Half`) and paints the form `/Fm`, whose content
/// sets its own alpha back to 1 (`/Opaque`) and fills x 100..300, y 100..300 red. `group` is
/// the form's `/Group` entry, if any.
fn group_page(group: &str) -> Vec<u8> {
    let content = b"/Opaque gs 1 0 0 rg 100 100 200 200 re f";
    assemble(vec![
        b"<</Type/Catalog/Pages 2 0 R>>".to_vec(),
        b"<</Type/Pages/Kids[3 0 R]/Count 1>>".to_vec(),
        format!(
            "<</Type/Page/Parent 2 0 R{A4}/Resources<</XObject<</Fm 5 0 R>>\
             /ExtGState<</Half<</ca 0.5>>>>>>/Contents 4 0 R>>"
        )
        .into_bytes(),
        stream_object("<</Length 13>>", b"/Half gs /Fm Do"),
        stream_object(
            &format!(
                "<</Type/XObject/Subtype/Form/BBox[0 0 595 842]{group}\
                  /Resources<</ExtGState<</Opaque<</ca 1>>>>>>/Length {}>>",
                content.len()
            ),
            content,
        ),
    ])
}

#[test]
fn a_transparency_group_is_composited_with_the_alpha_it_is_painted_with() {
    // The alpha inside the group does not undo the one the group is painted with: half red.
    let page = render(&group_page("/Group<</S/Transparency>>"), &PT);
    let got = px(&page, 200, 842 - 200);
    assert!(near(got, [255, 128, 128]), "{got:?}");
}

#[test]
fn a_group_on_a_small_form_is_composited_inside_its_box_only() {
    // A blue page; a form whose box is x 100..300, y 100..300 paints red over all of the page
    // inside a group at half alpha, multiplied. Inside the box: blue x red; outside: blue.
    let content = b"1 0 0 rg 0 0 595 842 re f";
    let page: &[u8] = b"0 0 1 rg 0 0 595 842 re f /Mul gs /Fm Do";
    let pdf = assemble(vec![
        b"<</Type/Catalog/Pages 2 0 R>>".to_vec(),
        b"<</Type/Pages/Kids[3 0 R]/Count 1>>".to_vec(),
        format!(
            "<</Type/Page/Parent 2 0 R{A4}/Resources<</XObject<</Fm 5 0 R>>\
             /ExtGState<</Mul<</ca 0.5/BM/Multiply>>>>>>/Contents 4 0 R>>"
        )
        .into_bytes(),
        stream_object(&format!("<</Length {}>>", page.len()), page),
        stream_object(
            &format!(
                "<</Type/XObject/Subtype/Form/BBox[100 100 300 300]\
                  /Group<</S/Transparency>>/Length {}>>",
                content.len()
            ),
            content,
        ),
    ]);
    let page = render(&pdf, &PT);
    // Multiply of red over blue is black; at half alpha, half blue.
    let inside = px(&page, 200, 842 - 200);
    assert!(near(inside, [0, 0, 128]), "{inside:?}");
    for (x, y) in [
        (50, 842 - 50),
        (99, 842 - 200),
        (301, 842 - 200),
        (200, 842 - 301),
    ] {
        let outside = px(&page, x, y);
        assert_eq!(outside, [0, 0, 255], "({x}, {y})");
    }
}

#[test]
fn a_form_that_is_not_a_group_paints_with_the_alpha_its_content_sets() {
    let page = render(&group_page(""), &PT);
    let got = px(&page, 200, 842 - 200);
    assert!(near(got, RED), "{got:?}");
}

#[test]
fn a_form_whose_subtype_is_an_indirect_object_is_painted() {
    let content = b"1 0 0 rg 100 100 200 200 re f";
    let page = render(
        &assemble(vec![
            b"<</Type/Catalog/Pages 2 0 R>>".to_vec(),
            b"<</Type/Pages/Kids[3 0 R]/Count 1>>".to_vec(),
            format!(
                "<</Type/Page/Parent 2 0 R{A4}/Resources<</XObject<</Fm 5 0 R>>>>\
                 /Contents 4 0 R>>"
            )
            .into_bytes(),
            stream_object("<</Length 6>>", b"/Fm Do"),
            stream_object(
                &format!(
                    "<</Type/XObject/Subtype 6 0 R/BBox[0 0 595 842]/Length {}>>",
                    content.len()
                ),
                content,
            ),
            b"/Form".to_vec(),
        ]),
        &PT,
    );
    let got = px(&page, 200, 842 - 200);
    assert!(near(got, RED), "{got:?}");
}

/// A 16 x 8 JBIG2 page (an immediate generic region, MMR-coded), white on the left half and
/// black on the right, as MuPDF renders it.
const JBIG2_HALVES: &[u8] = include_bytes!("fixtures/halves_white_black_16x8.jb2");

fn jbig2_page(entries: &str) -> RasteredPage {
    let image = stream_object(
        &format!(
            "<</Type/XObject/Subtype/Image/Width 16/Height 8{entries}\
              /Filter/JBIG2Decode/Length {}>>",
            JBIG2_HALVES.len()
        ),
        JBIG2_HALVES,
    );
    render(
        &page_pdf_with_xobjects(
            A4,
            b"1 0 0 rg q 160 0 0 80 100 100 cm /B Do Q",
            vec![("B", image)],
        ),
        &PT,
    )
}

#[test]
fn a_jbig2_image_is_decoded() {
    let page = jbig2_page("/ColorSpace/DeviceGray/BitsPerComponent 1");
    assert!(
        near(px(&page, 120, 842 - 140), WHITE),
        "{:?}",
        px(&page, 120, 702)
    );
    assert!(
        near(px(&page, 240, 842 - 140), [0, 0, 0]),
        "{:?}",
        px(&page, 240, 702)
    );
    assert!(page.gaps.is_empty(), "{:?}", page.gaps);
}

#[test]
fn a_jbig2_stencil_mask_paints_the_fill_color() {
    let page = jbig2_page("/ImageMask true");
    assert!(near(px(&page, 120, 842 - 140), WHITE));
    assert!(near(px(&page, 240, 842 - 140), RED));
    assert!(page.gaps.is_empty(), "{:?}", page.gaps);
}

/// A page drawing a JPEG 2000 image over x 100..260, y 100..180.
fn jpx_page(entries: &str, data: &[u8]) -> RasteredPage {
    let image = stream_object(
        &format!(
            "<</Type/XObject/Subtype/Image{entries}/BitsPerComponent 8/Filter/JPXDecode/Length {}>>",
            data.len()
        ),
        data,
    );
    render(
        &page_pdf_with_xobjects(A4, b"q 160 0 0 80 100 100 cm /J Do Q", vec![("J", image)]),
        &PT,
    )
}

#[test]
fn a_jpeg_2000_image_is_decoded_in_its_own_color_space() {
    // A JP2 file, red on the left half and blue on the right (as MuPDF renders it); the
    // dictionary gives no /ColorSpace, so the file's own (sRGB) is used.
    let page = jpx_page(
        "/Width 8/Height 4",
        include_bytes!("fixtures/halves_red_blue_8x4.jp2"),
    );
    assert!(
        near(px(&page, 120, 842 - 140), RED),
        "{:?}",
        px(&page, 120, 702)
    );
    assert!(
        near(px(&page, 240, 842 - 140), [0, 0, 255]),
        "{:?}",
        px(&page, 240, 702)
    );
    assert!(page.gaps.is_empty(), "{:?}", page.gaps);
}

#[test]
fn a_jpeg_2000_codestream_is_read_in_the_dictionary_s_color_space() {
    // A bare codestream, black on the left and white on the right, under /DeviceGray.
    let page = jpx_page(
        "/Width 8/Height 4/ColorSpace/DeviceGray",
        include_bytes!("fixtures/halves_black_white_8x4.j2k"),
    );
    assert!(near(px(&page, 120, 842 - 140), [0, 0, 0]));
    assert!(near(px(&page, 240, 842 - 140), WHITE));
    assert!(page.gaps.is_empty(), "{:?}", page.gaps);
}

#[test]
fn a_jpeg_2000_image_of_another_size_than_declared_is_reported() {
    for size in ["/Width 16/Height 4", "/Width 4/Height 4"] {
        let page = jpx_page(size, include_bytes!("fixtures/halves_red_blue_8x4.jp2"));
        assert_eq!(page.gaps.images, 1, "{size}: {:?}", page.gaps);
    }
}

#[test]
fn a_stencil_mask_paints_the_fill_color_where_it_marks() {
    // 2 x 1 stencil: bit 0 (left) marks, bit 1 (right) does not.
    let stencil = stream_object(
        "<</Type/XObject/Subtype/Image/Width 2/Height 1/ImageMask true/Length 1>>",
        &[0b0100_0000],
    );
    let page = render(
        &page_pdf_with_xobjects(
            A4,
            b"0 0 1 rg q 200 0 0 100 100 100 cm /S Do Q",
            vec![("S", stencil)],
        ),
        &PT,
    );
    assert!(
        near(px(&page, 150, 842 - 150), [0, 0, 255]),
        "left half marks"
    );
    assert!(
        near(px(&page, 250, 842 - 150), WHITE),
        "right half does not"
    );
}

#[test]
fn text_is_reported_as_not_painted_except_invisible_text() {
    // A symbolic font of unknown design, not embedded: nothing can stand in for it.
    let page = render(
        &font_page(
            "<</Type/Font/Subtype/TrueType/BaseFont/UnpdfPictographs/FontDescriptor 6 0 R>>",
            vec![b"<</Type/FontDescriptor/FontName/UnpdfPictographs/Flags 4/FontBBox[0 0 1000 800]\
                   /ItalicAngle 0/Ascent 800/Descent -200/CapHeight 800/StemV 80>>"
                .to_vec()],
            b"BT /F1 12 Tf 72 700 Td (Shown text) Tj ET BT 3 Tr /F1 12 Tf 72 680 Td (OCR layer) Tj ET",
        ),
        &PT,
    );
    assert_eq!(page.gaps.text_runs, 1);
    assert_eq!(page.substituted_text_runs, 0);
}

/// Whether any pixel of the box `x0..x1` × `y0..y1` (from the top-left) is dark.
fn inked(page: &RasteredPage, x0: u32, x1: u32, y0: u32, y1: u32) -> bool {
    (y0..y1).any(|y| (x0..x1).any(|x| px(page, x, y).iter().all(|&c| c < 128)))
}

/// `Hello` in Helvetica at 40 pt, its baseline at y 700: ink between x 72 and about 170.
const HELLO_HELVETICA: &[u8] = b"BT /F1 40 Tf 72 700 Td (Hello) Tj ET";

#[cfg(feature = "standard-fonts")]
#[test]
fn a_standard_font_that_is_not_embedded_is_drawn_in_a_stand_in_face() {
    let page = render(&page_pdf("", A4, HELLO_HELVETICA), &PT);
    assert!(
        inked(&page, 72, 175, 842 - 732, 842 - 700),
        "the word is painted"
    );
    assert!(
        !inked(&page, 180, 300, 842 - 732, 842 - 700),
        "and ends where its widths do"
    );
    assert!(page.gaps.is_empty(), "{:?}", page.gaps);
    assert_eq!(page.substituted_text_runs, 1);
}

#[cfg(feature = "standard-fonts")]
#[test]
fn a_stand_in_glyph_is_fitted_to_the_width_the_font_gives_it() {
    // `/Widths` makes every glyph 2000 units, nearly three times Helvetica's 722-unit `H`;
    // the fit is capped at twice the face's own width.
    let widths = vec!["2000"; 224].join(" ");
    let pdf = font_page(
        &format!(
            "<</Type/Font/Subtype/TrueType/BaseFont/Arial/FirstChar 32/LastChar 255\
              /Widths[{widths}]/Encoding/WinAnsiEncoding/FontDescriptor 6 0 R>>"
        ),
        vec![
            b"<</Type/FontDescriptor/FontName/Arial/Flags 32/FontBBox[0 0 1000 800]\
               /ItalicAngle 0/Ascent 800/Descent -200/CapHeight 700/StemV 80>>"
                .to_vec(),
        ],
        b"BT /F1 40 Tf 72 700 Td (H) Tj ET",
    );
    let page = render(&pdf, &PT);
    // Drawn at its own width the `H` would stop near x 98; stretched, its ink reaches on.
    assert!(
        inked(&page, 120, 150, 842 - 730, 842 - 700),
        "the glyph is stretched"
    );
    assert_eq!(page.substituted_text_runs, 1);
}

/// Whether some pixel in `x0..x1` × `y0..y1` is within `near` of `color`.
#[cfg(feature = "standard-fonts")]
fn has_color(page: &RasteredPage, x0: u32, x1: u32, y0: u32, y1: u32, color: [u8; 3]) -> bool {
    (y0..y1).any(|y| (x0..x1).any(|x| near(px(page, x, y), color)))
}

#[cfg(feature = "standard-fonts")]
#[test]
fn text_in_a_shading_pattern_is_painted_in_its_colors() {
    // Red up to x 90, blue from x 140, across `Hello`.
    let resources = format!(
        "/Resources<</Pattern<</P0<</PatternType 2/Shading<</ShadingType 2/ColorSpace/DeviceRGB\
          /Coords[90 0 140 0]/Function {RED_TO_BLUE}/Extend[true true]>>>>>>>>"
    );
    let page = render(
        &page_pdf(
            &resources,
            A4,
            b"/Pattern cs /P0 scn BT /F1 40 Tf 72 700 Td (Hello) Tj ET",
        ),
        &PT,
    );
    assert!(
        has_color(&page, 72, 90, 842 - 732, 842 - 700, RED),
        "red at the start"
    );
    assert!(
        has_color(&page, 140, 175, 842 - 732, 842 - 700, [0, 0, 255]),
        "blue at the end"
    );
    assert!(page.gaps.is_empty(), "{:?}", page.gaps);
}

/// A page whose resources hold the tiling pattern `/P0` (an indirect stream, as a pattern with a
/// content stream must be), the color spaces `/CS0` = `[/Pattern /DeviceRGB]`, `/CS1`, a
/// pattern space over a `Separation` that gives no RGB color, and `/CS2`, one over a `DeviceN`
/// whose transform does not read; and `/F1` Helvetica.
fn tiling_pdf(pattern_entries: &str, cell: &[u8], content: &[u8]) -> Vec<u8> {
    assemble(vec![
        b"<</Type/Catalog/Pages 2 0 R>>".to_vec(),
        b"<</Type/Pages/Kids[3 0 R]/Count 1>>".to_vec(),
        format!(
            "<</Type/Page/Parent 2 0 R{A4}/Resources<</Pattern<</P0 5 0 R>>\
             /ColorSpace<</CS0[/Pattern/DeviceRGB]/CS1[/Pattern[/Separation/X/DeviceRGB\
             <</FunctionType 2/Domain[0 1]/C0[1]/C1[0]/N 1>>]]\
             /CS2[/Pattern[/DeviceN[/A/B]/DeviceRGB<</FunctionType 9>>]]>>/Font<</F1 6 0 R>>>>\
             /Contents 4 0 R>>"
        )
        .into_bytes(),
        stream_object(&format!("<</Length {}>>", content.len()), content),
        stream_object(
            &format!(
                "<</Type/Pattern/PatternType 1/TilingType 1{pattern_entries}/Length {}>>",
                cell.len()
            ),
            cell,
        ),
        b"<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>".to_vec(),
    ])
}

/// A red cell 10 pt square, repeated every 20 pt: its content paints the whole 20 pt step,
/// but the `/BBox` clips it to its own 10.
const RED_CHECKS: &str = "/PaintType 1/BBox[0 0 10 10]/XStep 20/YStep 20/Resources<<>>";

const RED_CELL: &[u8] = b"1 0 0 rg 0 0 20 20 re f";

#[test]
fn a_tiling_pattern_repeats_its_cell_across_a_path() {
    let page = render(
        &tiling_pdf(
            RED_CHECKS,
            RED_CELL,
            b"/Pattern cs /P0 scn 100 100 200 200 re f",
        ),
        &PT,
    );
    // Pattern space is the page's: a cell at every multiple of 20, red over its first 10.
    for (x, y, expected) in [
        (105, 105, RED),
        (125, 105, RED),
        (245, 285, RED),
        (115, 105, WHITE), // past the cell's box, inside its step
        (105, 115, WHITE),
        (105, 50, WHITE), // outside the path
    ] {
        let got = px(&page, x, 842 - y - 1);
        assert!(near(got, expected), "({x}, {y}): {got:?}");
    }
    assert!(page.gaps.is_empty(), "{:?}", page.gaps);
}

#[test]
fn a_tiling_pattern_is_placed_by_its_matrix() {
    let page = render(
        &tiling_pdf(
            &format!("{RED_CHECKS}/Matrix[1 0 0 1 5 0]"),
            RED_CELL,
            b"/Pattern cs /P0 scn 100 100 200 200 re f",
        ),
        &PT,
    );
    // Moved 5 pt right: cells start at x = 5, 25, ...
    assert!(near(px(&page, 108, 842 - 106), RED));
    assert!(near(px(&page, 102, 842 - 106), WHITE));
    assert!(near(px(&page, 116, 842 - 106), WHITE));
}

#[test]
fn an_uncolored_tiling_pattern_paints_its_cell_in_the_color_given_with_it() {
    // The cell's own color (green) is ignored: an uncolored pattern is a shape.
    let page = render(
        &tiling_pdf(
            "/PaintType 2/BBox[0 0 10 10]/XStep 20/YStep 20/Resources<<>>",
            b"0 1 0 rg 0 0 10 10 re f",
            b"/CS0 cs 0 0 1 /P0 scn 100 100 200 200 re f",
        ),
        &PT,
    );
    assert!(
        near(px(&page, 105, 842 - 106), [0, 0, 255]),
        "{:?}",
        px(&page, 105, 736)
    );
    assert!(near(px(&page, 115, 842 - 106), WHITE));
    assert!(page.gaps.is_empty(), "{:?}", page.gaps);
}

#[test]
fn a_tiling_pattern_painting_itself_ends_and_is_reported() {
    // The cell fills with the pattern itself: the nesting stops, and what it left is a gap.
    let page = render(
        &tiling_pdf(
            "/PaintType 1/BBox[0 0 10 10]/XStep 10/YStep 10/Resources<<>>",
            b"/Pattern cs /P0 scn 0 0 10 10 re f",
            b"/Pattern cs /P0 scn 100 100 200 200 re f",
        ),
        &PT,
    );
    assert!(page.gaps.shadings > 0, "{:?}", page.gaps);
}

#[cfg(feature = "standard-fonts")]
#[test]
fn text_in_a_tiling_pattern_is_painted_in_its_cells() {
    let page = render(
        &tiling_pdf(
            "/PaintType 1/BBox[0 0 10 10]/XStep 10/YStep 10/Resources<<>>",
            b"1 0 0 rg 0 0 10 10 re f",
            b"/Pattern cs /P0 scn BT /F1 40 Tf 72 700 Td (Hello) Tj ET",
        ),
        &PT,
    );
    assert!(
        has_color(&page, 72, 175, 842 - 732, 842 - 700, RED),
        "the glyphs are red"
    );
    assert!(page.gaps.is_empty(), "{:?}", page.gaps);
}

#[cfg(not(feature = "standard-fonts"))]
#[test]
fn without_stand_in_faces_a_font_that_is_not_embedded_is_a_gap() {
    let page = render(&page_pdf("", A4, HELLO_HELVETICA), &PT);
    assert_eq!(page.gaps.text_runs, 1);
    assert_eq!(page.substituted_text_runs, 0);
}

#[test]
fn the_png_is_the_page() {
    let page = render(&page_pdf("", A4, b"1 0 0 rg 0 0 10 10 re f"), &PT);
    let png = page.to_png();
    assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
    assert_eq!(u32::from_be_bytes(png[16..20].try_into().unwrap()), 595);
    assert_eq!(u32::from_be_bytes(png[20..24].try_into().unwrap()), 842);
}

#[test]
fn a_page_out_of_range_is_an_error() {
    let parser = PdfParser::from_bytes(&page_pdf("", A4, b"")).unwrap();
    assert!(matches!(
        parser.render_page(2, &PT),
        Err(unpdf::Error::PageOutOfRange(2, 1))
    ));
}

// ---------------------------------------------------------------------------------------
// Text. The fixture fonts (tests/fixtures/make_square_fonts.py) draw `A` as a filled square
// over 100..900 x 0..800 of a 1000-unit em; `space` has no outline.
const SQUARE_TTF: &[u8] = include_bytes!("fixtures/square.ttf");

const SQUARE_CFF: &[u8] = include_bytes!("fixtures/square.cff");

/// One page drawing `content` with `/F1` = `font` (object 5); `extra` objects follow from 6.
fn font_page(font: &str, extra: Vec<Vec<u8>>, content: &[u8]) -> Vec<u8> {
    let mut objects = vec![
        b"<</Type/Catalog/Pages 2 0 R>>".to_vec(),
        b"<</Type/Pages/Kids[3 0 R]/Count 1>>".to_vec(),
        format!("<</Type/Page/Parent 2 0 R{A4}/Resources<</Font<</F1 5 0 R>>>>/Contents 4 0 R>>")
            .into_bytes(),
        stream_object(&format!("<</Length {}>>", content.len()), content),
        font.as_bytes().to_vec(),
    ];
    objects.extend(extra);
    common::assemble(objects)
}

fn font_file(subtype: &str, data: &[u8]) -> Vec<u8> {
    stream_object(&format!("<<{subtype}/Length {}>>", data.len()), data)
}

/// `A` at 100 pt, its square over x 110..190 and y 100..180 of the page.
const SHOW_A: &[u8] = b"BT /F1 100 Tf 100 100 Td (A) Tj ET";

fn assert_square_painted(page: &RasteredPage) {
    assert!(
        near(px(page, 150, 842 - 140), [0, 0, 0]),
        "inside the glyph: {:?}",
        px(page, 150, 702)
    );
    assert!(near(px(page, 105, 842 - 140), WHITE), "left of it");
    assert!(near(px(page, 150, 842 - 190), WHITE), "above it");
    assert_eq!(page.gaps.text_runs, 0, "{:?}", page.gaps);
}

#[test]
fn a_simple_truetype_font_is_drawn() {
    let pdf = font_page(
        "<</Type/Font/Subtype/TrueType/BaseFont/UnpdfSquare/FirstChar 32/LastChar 65\
          /Widths[250 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 1000]\
          /Encoding/WinAnsiEncoding/FontDescriptor 6 0 R>>",
        vec![
            b"<</Type/FontDescriptor/FontName/UnpdfSquare/Flags 32/FontBBox[0 0 1000 800]\
               /ItalicAngle 0/Ascent 800/Descent -200/CapHeight 800/StemV 80/FontFile2 7 0 R>>"
                .to_vec(),
            font_file("", SQUARE_TTF),
        ],
        SHOW_A,
    );
    assert_square_painted(&render(&pdf, &PT));
}

#[test]
fn a_bare_cff_font_is_drawn() {
    let pdf = font_page(
        "<</Type/Font/Subtype/Type1/BaseFont/UnpdfSquareCFF/FirstChar 65/LastChar 65\
          /Widths[1000]/FontDescriptor 6 0 R>>",
        vec![
            b"<</Type/FontDescriptor/FontName/UnpdfSquareCFF/Flags 32/FontBBox[0 0 1000 800]\
               /ItalicAngle 0/Ascent 800/Descent -200/CapHeight 800/StemV 80/FontFile3 7 0 R>>"
                .to_vec(),
            font_file("/Subtype/Type1C", SQUARE_CFF),
        ],
        SHOW_A,
    );
    assert_square_painted(&render(&pdf, &PT));
}

/// A Type 1 program whose `A` is the fixture square, built the way the format stores it:
/// charstrings encrypted with key 4330 inside a private part encrypted with key 55665.
fn square_type1(encoding: &str) -> Vec<u8> {
    fn encrypt(plain: &[u8], key: u16) -> Vec<u8> {
        let mut r = key;
        [0u8; 4]
            .iter()
            .chain(plain)
            .map(|&p| {
                let c = p ^ (r >> 8) as u8;
                r = u16::from(c)
                    .wrapping_add(r)
                    .wrapping_mul(52845)
                    .wrapping_add(22719);
                c
            })
            .collect()
    }
    // hsbw 0 1000 · rmoveto 100 0 · hlineto 800 · vlineto 800 · hlineto -800 · closepath ·
    // endchar — numbers in the charstring encoding.
    let a = [
        139, 250, 124, 13, 239, 139, 21, 249, 180, 6, 249, 180, 7, 253, 180, 6, 9, 14,
    ];
    let notdef = [139, 139, 13, 14];
    let mut private = b"dup /Private 5 dict dup begin /lenIV 4 def /Subrs 0 array\n".to_vec();
    private.extend(b"2 index /CharStrings 2 dict dup begin\n");
    for (name, cs) in [("/.notdef", &notdef[..]), ("/A", &a[..])] {
        let e = encrypt(cs, 4330);
        private.extend(format!("{name} {} RD ", e.len()).as_bytes());
        private.extend(e);
        private.extend(b" ND\n");
    }
    private.extend(b"end end\nmark currentfile closefile\n");
    let mut program = format!(
        "%!FontType1-1.0: UnpdfSquareT1\n/FontMatrix [0.001 0 0 0.001 0 0] readonly def\n\
         /Encoding {encoding} def\ncurrentfile eexec\n"
    )
    .into_bytes();
    program.extend(encrypt(&private, 55665));
    program
}

fn type1_page(font_encoding: &str, program_encoding: &str, content: &[u8]) -> Vec<u8> {
    let program = square_type1(program_encoding);
    font_page(
        &format!(
            "<</Type/Font/Subtype/Type1/BaseFont/UnpdfSquareT1/FirstChar 65/LastChar 66\
              /Widths[1000 1000]{font_encoding}/FontDescriptor 6 0 R>>"
        ),
        vec![
            b"<</Type/FontDescriptor/FontName/UnpdfSquareT1/Flags 32/FontBBox[0 0 1000 800]\
               /ItalicAngle 0/Ascent 800/Descent -200/CapHeight 800/StemV 80/FontFile 7 0 R>>"
                .to_vec(),
            stream_object(
                &format!(
                    "<</Length1 {} /Length2 0 /Length3 0/Length {}>>",
                    program.len(),
                    program.len()
                ),
                &program,
            ),
        ],
        content,
    )
}

#[test]
fn a_type1_font_is_drawn() {
    let pdf = type1_page("/Encoding/WinAnsiEncoding", "StandardEncoding", SHOW_A);
    assert_square_painted(&render(&pdf, &PT));
}

#[test]
fn a_type1_font_without_an_encoding_uses_its_own() {
    // The program's encoding puts `A` at code 66 (`B`); the PDF font names no encoding.
    let pdf = type1_page(
        "",
        "256 array 0 1 255 {1 index exch /.notdef put} for dup 66 /A put readonly",
        b"BT /F1 100 Tf 100 100 Td (B) Tj ET",
    );
    assert_square_painted(&render(&pdf, &PT));
}

#[test]
fn a_type1_glyph_is_found_by_its_differences_name() {
    let pdf = type1_page(
        "/Encoding<</Differences[66/A]>>",
        "StandardEncoding",
        b"BT /F1 100 Tf 100 100 Td (B) Tj ET",
    );
    assert_square_painted(&render(&pdf, &PT));
}

#[test]
fn a_composite_identity_font_is_drawn_by_glyph_index() {
    // Identity-H: the two-byte code is the CID, and CIDToGIDMap /Identity makes it the glyph
    // index — glyph 2 is `A`.
    let pdf = font_page(
        "<</Type/Font/Subtype/Type0/BaseFont/UnpdfSquare/Encoding/Identity-H\
          /DescendantFonts[6 0 R]>>",
        vec![
            b"<</Type/Font/Subtype/CIDFontType2/BaseFont/UnpdfSquare\
               /CIDSystemInfo<</Registry(Adobe)/Ordering(Identity)/Supplement 0>>\
               /FontDescriptor 7 0 R/DW 1000/CIDToGIDMap/Identity>>"
                .to_vec(),
            b"<</Type/FontDescriptor/FontName/UnpdfSquare/Flags 4/FontBBox[0 0 1000 800]\
               /ItalicAngle 0/Ascent 800/Descent -200/CapHeight 800/StemV 80/FontFile2 8 0 R>>"
                .to_vec(),
            font_file("", SQUARE_TTF),
        ],
        b"BT /F1 100 Tf 100 100 Td <0002> Tj ET",
    );
    assert_square_painted(&render(&pdf, &PT));
}

/// Glyphs advance by the widths extraction measures with: two `A`s 1000 units wide sit side
/// by side, the second starting 100 pt after the first.
#[test]
fn glyphs_advance_by_their_widths() {
    let pdf = font_page(
        "<</Type/Font/Subtype/TrueType/BaseFont/UnpdfSquare/FirstChar 65/LastChar 65\
          /Widths[1000]/Encoding/WinAnsiEncoding/FontDescriptor 6 0 R>>",
        vec![
            b"<</Type/FontDescriptor/FontName/UnpdfSquare/Flags 32/FontBBox[0 0 1000 800]\
               /ItalicAngle 0/Ascent 800/Descent -200/CapHeight 800/StemV 80/FontFile2 7 0 R>>"
                .to_vec(),
            font_file("", SQUARE_TTF),
        ],
        b"BT /F1 100 Tf 100 100 Td (AA) Tj ET",
    );
    let page = render(&pdf, &PT);
    assert!(near(px(&page, 150, 842 - 140), [0, 0, 0]));
    assert!(
        near(px(&page, 200, 842 - 140), WHITE),
        "the gap between the squares"
    );
    assert!(
        near(px(&page, 250, 842 - 140), [0, 0, 0]),
        "the second square"
    );
}

#[test]
fn invisible_text_paints_nothing_and_is_no_gap() {
    let pdf = font_page(
        "<</Type/Font/Subtype/TrueType/BaseFont/UnpdfSquare/FirstChar 65/LastChar 65\
          /Widths[1000]/Encoding/WinAnsiEncoding/FontDescriptor 6 0 R>>",
        vec![
            b"<</Type/FontDescriptor/FontName/UnpdfSquare/Flags 32/FontBBox[0 0 1000 800]\
               /ItalicAngle 0/Ascent 800/Descent -200/CapHeight 800/StemV 80/FontFile2 7 0 R>>"
                .to_vec(),
            font_file("", SQUARE_TTF),
        ],
        b"BT 3 Tr /F1 100 Tf 100 100 Td (A) Tj ET",
    );
    let page = render(&pdf, &PT);
    assert!(near(px(&page, 150, 842 - 140), WHITE));
    assert!(page.gaps.is_empty());
}

/// Text in a clipping mode becomes the clip at `ET` (ISO 32000-1 §9.3.6): what is painted
/// after it shows through the glyphs only, until the state is restored. Mode 7 paints
/// nothing itself; mode 4 fills the glyphs and clips too.
#[test]
fn text_in_a_clipping_mode_clips_what_is_painted_after_it() {
    let square = |content: &[u8]| {
        font_page(
            "<</Type/Font/Subtype/TrueType/BaseFont/UnpdfSquare/FirstChar 65/LastChar 65              /Widths[1000]/Encoding/WinAnsiEncoding/FontDescriptor 6 0 R>>",
            vec![
                b"<</Type/FontDescriptor/FontName/UnpdfSquare/Flags 32/FontBBox[0 0 1000 800]                   /ItalicAngle 0/Ascent 800/Descent -200/CapHeight 800/StemV 80/FontFile2 7 0 R>>"
                    .to_vec(),
                font_file("", SQUARE_TTF),
            ],
            content,
        )
    };
    let inside = (150, 842 - 140);
    let outside = (300, 842 - 400);

    let clipped = render(
        &square(b"q BT 7 Tr /F1 100 Tf 100 100 Td (A) Tj ET 1 0 0 rg 0 0 595 842 re f Q"),
        &PT,
    );
    assert!(near(px(&clipped, inside.0, inside.1), RED));
    assert!(near(px(&clipped, outside.0, outside.1), WHITE));

    // The clip ends with the state that holds it.
    let restored = render(
        &square(b"q BT 7 Tr /F1 100 Tf 100 100 Td (A) Tj ET Q 1 0 0 rg 0 0 595 842 re f"),
        &PT,
    );
    assert!(near(px(&restored, outside.0, outside.1), RED));

    // Mode 4 fills the glyph and clips: a blue fill after it lands on the glyph only.
    let filled = render(
        &square(b"q 1 0 0 rg BT 4 Tr /F1 100 Tf 100 100 Td (A) Tj ET 0 0 1 rg 0 0 50 842 re f Q"),
        &PT,
    );
    assert!(near(px(&filled, inside.0, inside.1), RED));
    assert!(near(px(&filled, 20, 842 - 140), WHITE));
}

/// The crop box is what a viewer shows and the default region; the media box is the whole
/// sheet.
#[test]
fn the_crop_box_is_painted_unless_the_media_box_is_asked_for() {
    let pdf = page_pdf(
        "",
        &format!("{A4}/CropBox[100 100 300 400]"),
        b"1 0 0 rg 100 100 20 20 re f",
    );
    let crop = render(&pdf, &PT);
    assert_eq!((crop.width, crop.height), (200, 300));
    assert!(
        near(px(&crop, 10, 300 - 10), RED),
        "the crop box's corner is the raster's"
    );

    let media = render(
        &pdf,
        &RasterOptions {
            region: PageRegion::Media,
            ..PT
        },
    );
    assert_eq!((media.width, media.height), (595, 842));
}

/// A page whose `/ExtGState` resource `/M` carries `entry` (a `/BM` value) and whose content
/// is `content`; the form `/Fm` (when `content` paints it) fills x 100..200, y 100..200 yellow.
fn blend_page(entry: &str, content: &[u8]) -> Vec<u8> {
    let form = b"1 1 0 rg 100 100 100 100 re f";
    assemble(vec![
        b"<</Type/Catalog/Pages 2 0 R>>".to_vec(),
        b"<</Type/Pages/Kids[3 0 R]/Count 1>>".to_vec(),
        format!(
            "<</Type/Page/Parent 2 0 R{A4}/Resources<</XObject<</Fm 5 0 R>>\
             /ExtGState<</M<</BM{entry}>>>>>>/Contents 4 0 R>>"
        )
        .into_bytes(),
        stream_object(&format!("<</Length {}>>", content.len()), content),
        stream_object(
            &format!(
                "<</Type/XObject/Subtype/Form/BBox[0 0 595 842]/Group<</S/Transparency>>\
                  /Length {}>>",
                form.len()
            ),
            form,
        ),
    ])
}

/// Where the squares of the blend tests are painted.
fn at_square(page: &RasteredPage) -> [u8; 3] {
    px(page, 150, 842 - 150)
}

const YELLOW_OVER: &[u8] = b"/M gs 1 1 0 rg 100 100 100 100 re f";

#[test]
fn a_multiply_highlight_leaves_the_text_under_it_dark() {
    // Black underneath, a yellow rectangle multiplied over it: black stays black. Painted
    // as Normal it would cover it.
    let under = b"0 g 100 100 100 100 re f ";
    let content = [under.as_slice(), YELLOW_OVER].concat();
    let page = render(&blend_page("/Multiply", &content), &PT);
    assert!(near(at_square(&page), [0, 0, 0]), "{:?}", at_square(&page));
    let page = render(&blend_page("/Normal", &content), &PT);
    assert!(
        near(at_square(&page), [255, 255, 0]),
        "{:?}",
        at_square(&page)
    );
    // Over white, multiplying by yellow is yellow.
    let page = render(&blend_page("/Multiply", YELLOW_OVER), &PT);
    assert!(
        near(at_square(&page), [255, 255, 0]),
        "{:?}",
        at_square(&page)
    );
}

#[test]
fn the_separable_and_non_separable_modes_combine_as_the_standard_says() {
    // Red underneath, then a rectangle in a blend mode. The results are §11.3.5's formulas
    // on (1,0,0) and the source (1,1,0) / (0,0,1).
    let red = b"1 0 0 rg 100 100 100 100 re f ";
    let cases: [(&str, &[u8], [u8; 3]); 5] = [
        // Screen: 1 - (1-cb)(1-cs)
        ("/Screen", b"0 0 1 rg", [255, 0, 255]),
        // Darken: min
        ("/Darken", b"1 1 0 rg", [255, 0, 0]),
        // Lighten: max
        ("/Lighten", b"1 1 0 rg", [255, 255, 0]),
        // Difference: |cb - cs|
        ("/Difference", b"1 1 0 rg", [0, 255, 0]),
        // Exclusion: cb + cs - 2 cb cs
        ("/Exclusion", b"0 0 1 rg", [255, 0, 255]),
    ];
    for (mode, color, expected) in cases {
        let content = [red.as_slice(), b"/M gs ", color, b" 100 100 100 100 re f"].concat();
        let page = render(&blend_page(mode, &content), &PT);
        assert!(
            near(at_square(&page), expected),
            "{mode}: {:?}, want {expected:?}",
            at_square(&page)
        );
    }
}

#[test]
fn a_blend_mode_array_applies_its_first_known_name() {
    let under = b"0 g 100 100 100 100 re f ";
    let content = [under.as_slice(), YELLOW_OVER].concat();
    let page = render(&blend_page("[/NotAMode/Multiply/Screen]", &content), &PT);
    assert!(near(at_square(&page), [0, 0, 0]), "{:?}", at_square(&page));
    // A name no mode goes by leaves the paint Normal.
    let page = render(&blend_page("/NotAMode", &content), &PT);
    assert!(
        near(at_square(&page), [255, 255, 0]),
        "{:?}",
        at_square(&page)
    );
}

#[test]
fn a_blend_mode_is_part_of_the_graphics_state() {
    // Set inside q ... Q it ends with the Q: the second rectangle is Normal.
    let content = b"0 g 100 100 100 100 re f q /M gs 1 1 0 rg 100 100 50 100 re f Q \
                    1 1 0 rg 150 100 50 100 re f";
    let page = render(&blend_page("/Multiply", content), &PT);
    assert!(near(px(&page, 125, 842 - 150), [0, 0, 0]));
    assert!(near(px(&page, 175, 842 - 150), [255, 255, 0]));
}

#[test]
fn a_form_painted_with_a_blend_mode_is_blended_as_one_group() {
    // The form paints yellow in Normal (its own state starts Normal); the group is multiplied
    // onto the black under it.
    let content = b"0 g 100 100 100 100 re f /M gs /Fm Do";
    let page = render(&blend_page("/Multiply", content), &PT);
    assert!(near(at_square(&page), [0, 0, 0]), "{:?}", at_square(&page));
    assert!(page.gaps.is_empty(), "{:?}", page.gaps);
}

/// A page whose `/ExtGState` has `/Mk` (the soft mask `smask` describes, its group `/G` the
/// form that paints `mask_content`) and `/Off` (`/SMask /None`), painting `content`.
fn smask_page(smask: &str, mask_content: &[u8], content: &[u8]) -> Vec<u8> {
    smask_page_in(smask, "", mask_content, content)
}

/// [`smask_page`] with `group` added to the mask form's `/Group` dictionary (its `/CS`).
fn smask_page_in(smask: &str, group: &str, mask_content: &[u8], content: &[u8]) -> Vec<u8> {
    assemble(vec![
        b"<</Type/Catalog/Pages 2 0 R>>".to_vec(),
        b"<</Type/Pages/Kids[3 0 R]/Count 1>>".to_vec(),
        format!(
            "<</Type/Page/Parent 2 0 R{A4}/Resources<</ExtGState<</Mk<</SMask\
             <</Type/Mask{smask}/G 5 0 R>>>>/Off<</SMask/None>>>>>>/Contents 4 0 R>>"
        )
        .into_bytes(),
        stream_object(&format!("<</Length {}>>", content.len()), content),
        stream_object(
            &format!(
                "<</Type/XObject/Subtype/Form/BBox[0 0 595 842]/Group<</S/Transparency{group}>>\
                  /Length {}>>",
                mask_content.len()
            ),
            mask_content,
        ),
    ])
}

/// A page painting the transparency-group form `/F` (content `form_content`) under the soft
/// mask `/Mk` (white over x 100..200, y 100..300), with `/Off` (`/SMask /None`) in the form's
/// resources.
fn masked_group_page(form_content: &[u8]) -> RasteredPage {
    let mask = b"1 g 100 100 100 200 re f";
    render(
        &assemble(vec![
            b"<</Type/Catalog/Pages 2 0 R>>".to_vec(),
            b"<</Type/Pages/Kids[3 0 R]/Count 1>>".to_vec(),
            format!(
                "<</Type/Page/Parent 2 0 R{A4}/Resources<</ExtGState<</Mk<</SMask                 <</Type/Mask/S/Luminosity/G 5 0 R>>>>>>/XObject<</F 6 0 R>>>>                 /Contents 4 0 R>>"
            )
            .into_bytes(),
            stream_object("<</Length 13>>", b"/Mk gs /F Do  "),
            stream_object(
                &format!(
                    "<</Type/XObject/Subtype/Form/BBox[0 0 595 842]/Group<</S/Transparency>>                      /Length {}>>",
                    mask.len()
                ),
                mask,
            ),
            stream_object(
                &format!(
                    "<</Type/XObject/Subtype/Form/BBox[0 0 595 842]/Group<</S/Transparency>>                      /Resources<</ExtGState<</Off<</SMask/None>>>>>>/Length {}>>",
                    form_content.len()
                ),
                form_content,
            ),
        ]),
        &PT,
    )
}

#[test]
fn a_soft_mask_applies_to_a_whole_group_whatever_its_content_sets() {
    // The form resets the soft mask to none and paints red over the page; the mask in effect
    // where the form is painted still shows only the part of the group inside it.
    let page = masked_group_page(b"/Off gs 1 0 0 rg 0 0 595 842 re f");
    assert!(
        near(px(&page, 150, 842 - 200), RED),
        "{:?}",
        px(&page, 150, 642)
    );
    assert!(
        near(px(&page, 400, 842 - 600), WHITE),
        "{:?}",
        px(&page, 400, 242)
    );
    assert!(page.gaps.is_empty(), "{:?}", page.gaps);
}

/// Red over the whole page, painted under the soft mask `/Mk`.
const RED_PAGE: &[u8] = b"/Mk gs 1 0 0 rg 0 0 595 842 re f";

/// The mask group's shape: x 100..200, y 100..300.
const IN_MASK: (u32, u32) = (150, 842 - 200);

const OUT_OF_MASK: (u32, u32) = (400, 842 - 400);

#[test]
fn a_luminosity_soft_mask_shows_the_paint_where_its_group_is_light() {
    let page = render(
        &smask_page("/S/Luminosity", b"1 g 100 100 100 200 re f", RED_PAGE),
        &PT,
    );
    assert!(near(px(&page, IN_MASK.0, IN_MASK.1), RED));
    assert!(near(px(&page, OUT_OF_MASK.0, OUT_OF_MASK.1), WHITE));
    assert!(page.gaps.is_empty(), "{:?}", page.gaps);
}

#[test]
fn a_luminosity_soft_mask_is_as_strong_as_its_groups_luminosity() {
    // Mid gray in the group: half of the red shows.
    let page = render(
        &smask_page("/S/Luminosity", b"0.5 g 100 100 100 200 re f", RED_PAGE),
        &PT,
    );
    let got = px(&page, IN_MASK.0, IN_MASK.1);
    assert!(
        near(got, [255, 128, 128]) || near(got, [255, 127, 127]),
        "{got:?}"
    );
}

#[test]
fn a_luminosity_soft_mask_is_painted_over_its_backdrop() {
    // The group is black where it paints and the backdrop (/BC) is white: the paint shows
    // everywhere but under the group.
    let page = render(
        &smask_page_in(
            "/S/Luminosity/BC[1]",
            "/CS/DeviceGray",
            b"0 g 100 100 100 200 re f",
            RED_PAGE,
        ),
        &PT,
    );
    assert!(near(px(&page, IN_MASK.0, IN_MASK.1), WHITE));
    assert!(near(px(&page, OUT_OF_MASK.0, OUT_OF_MASK.1), RED));
}

#[test]
fn a_backdrop_with_the_wrong_number_of_components_for_the_group_is_black() {
    // One component for a group that has the page's (RGB) space: not a color of that space.
    let page = render(
        &smask_page("/S/Luminosity/BC[1]", b"0 g 100 100 100 200 re f", RED_PAGE),
        &PT,
    );
    assert!(near(px(&page, OUT_OF_MASK.0, OUT_OF_MASK.1), WHITE));
}

#[test]
fn an_alpha_soft_mask_shows_the_paint_where_its_group_paints_anything() {
    // Black is opaque: the alpha mask does not care about the color.
    let page = render(
        &smask_page("/S/Alpha", b"0 g 100 100 100 200 re f", RED_PAGE),
        &PT,
    );
    assert!(near(px(&page, IN_MASK.0, IN_MASK.1), RED));
    assert!(near(px(&page, OUT_OF_MASK.0, OUT_OF_MASK.1), WHITE));
}

#[test]
fn a_soft_mask_ends_with_none_and_with_the_graphics_state_that_set_it() {
    let smask = smask_page(
        "/S/Luminosity",
        b"1 g 100 100 100 200 re f",
        // Masked red; none; then red again at the right; the mask set in q ... Q is gone.
        b"/Mk gs 1 0 0 rg 0 0 300 842 re f /Off gs 400 100 50 50 re f \
          q /Mk gs Q 0 0 1 rg 450 300 50 50 re f",
    );
    let page = render(&smask, &PT);
    assert!(near(px(&page, 425, 842 - 125), RED), "unmasked after /None");
    assert!(
        near(px(&page, 475, 842 - 325), [0, 0, 255]),
        "unmasked after Q"
    );
    assert!(
        near(px(&page, 250, 842 - 400), WHITE),
        "masked red outside the group"
    );
}

#[test]
fn a_soft_mask_whose_group_does_not_decode_is_reported_and_paints_unmasked() {
    let page = render(
        &assemble(vec![
            b"<</Type/Catalog/Pages 2 0 R>>".to_vec(),
            b"<</Type/Pages/Kids[3 0 R]/Count 1>>".to_vec(),
            format!(
                "<</Type/Page/Parent 2 0 R{A4}/Resources<</ExtGState<</Mk<</SMask\
                 <</S/Luminosity/G 5 0 R>>>>>>>>/Contents 4 0 R>>"
            )
            .into_bytes(),
            stream_object(&format!("<</Length {}>>", RED_PAGE.len()), RED_PAGE),
            stream_object(
                "<</Type/XObject/Subtype/Form/BBox[0 0 595 842]/Filter/FlateDecode/Length 4>>",
                b"nope",
            ),
        ]),
        &PT,
    );
    assert_eq!(page.gaps.soft_masks, 1, "{:?}", page.gaps);
    assert!(near(px(&page, OUT_OF_MASK.0, OUT_OF_MASK.1), RED));
}

#[test]
fn a_transfer_function_is_reported_and_the_mask_applied_without_it() {
    let page = render(
        &smask_page(
            "/S/Luminosity/TR/Custom",
            b"1 g 100 100 100 200 re f",
            RED_PAGE,
        ),
        &PT,
    );
    assert_eq!(page.gaps.soft_masks, 1, "{:?}", page.gaps);
    assert!(near(px(&page, IN_MASK.0, IN_MASK.1), RED));
    assert!(near(px(&page, OUT_OF_MASK.0, OUT_OF_MASK.1), WHITE));
}

#[derive(Clone, Copy, Debug)]
enum MissingText {
    Font,
    Glyph,
    Type3,
}

fn unpaintable_objects(kind: MissingText, entries: &str, content: &[u8]) -> Vec<Vec<u8>> {
    let type3 = b"<</Type/Font/Subtype/Type3/FontBBox[0 -200 1000 800]\
        /FontMatrix[0.001 0 0 0.001 0 0]/CharProcs<</A 9 0 R>>\
        /Encoding<</Type/Encoding/Differences[65/A/B]>>\
        /FirstChar 65/LastChar 66/Widths[1000 1000]/Resources<<>>>>"
        .to_vec();
    let font = match kind {
        MissingText::Type3 => type3.clone(),
        _ => b"<</Type/Font/Subtype/TrueType/BaseFont/UnpdfPictographs\
            /FirstChar 65/LastChar 66/Widths[1000 1000]\
            /Encoding<</Type/Encoding/Differences[65/A/B]>>/FontDescriptor 6 0 R>>"
            .to_vec(),
    };
    let file = match kind {
        MissingText::Glyph => "/FontFile2 7 0 R",
        _ => "",
    };
    let glyph = b"1000 0 0 -200 1000 800 d1 0 0 1000 800 re f";
    vec![
        b"<</Type/Catalog/Pages 2 0 R>>".to_vec(),
        b"<</Type/Pages/Kids[3 0 R]/Count 1>>".to_vec(),
        format!(
            "<</Type/Page/Parent 2 0 R{A4}{entries}\
            /Resources<</Font<</F1 5 0 R/F2 8 0 R>>>>/Contents 4 0 R>>"
        )
        .into_bytes(),
        stream_object(&format!("<</Length {}>>", content.len()), content),
        font,
        format!(
            "<</Type/FontDescriptor/FontName/UnpdfPictographs/Flags 4\
            /FontBBox[0 -200 1000 800]/ItalicAngle 0/Ascent 800/Descent -200\
            /CapHeight 800/StemV 80{file}>>"
        )
        .into_bytes(),
        font_file("", SQUARE_TTF),
        type3,
        stream_object(&format!("<</Length {}>>", glyph.len()), glyph),
    ]
}

fn unpaintable_text(kind: MissingText, entries: &str, content: &[u8]) -> Vec<u8> {
    assemble(unpaintable_objects(kind, entries, content))
}

#[test]
fn missing_text_is_reported_only_where_its_bounds_can_show() {
    for kind in [MissingText::Font, MissingText::Glyph, MissingText::Type3] {
        for (prefix, position, mode, expected) in [
            ("", "100 100", 0, 1),
            ("", "100 100", 3, 0),
            ("", "100 100", 7, 0),
            ("0 0 10 10 re W n", "100 100", 0, 0),
            ("W n", "100 100", 0, 0),
            ("", "700 100", 0, 0),
            ("", "-100 100", 0, 0),
            ("", "100 900", 0, 0),
            ("", "100 -100", 0, 0),
            ("", "580 100", 0, 1),
            ("125 100 10 10 re W n", "100 100", 0, 1),
            ("0 0 595 842 re 90 80 70 80 re W* n", "100 100", 0, 0),
        ] {
            let content = format!("{prefix} BT /F1 50 Tf {mode} Tr {position} Td (B) Tj ET");
            let page = render(&unpaintable_text(kind, "", content.as_bytes()), &PT);
            let expected = if matches!((mode, kind), (7, MissingText::Font | MissingText::Glyph)) {
                1
            } else {
                expected
            };
            assert_eq!(page.gaps.text_runs, expected, "{kind:?}: {content}");
        }
    }
}

#[test]
fn supported_text_does_not_make_a_hidden_missing_glyph_visible() {
    for kind in [MissingText::Glyph, MissingText::Type3] {
        for content in [
            "90 80 55 100 re W n BT /F1 50 Tf 100 100 Td (AB) Tj ET",
            "180 80 70 100 re W n BT /F1 50 Tf 100 100 Td [(B) -1000 (A)] TJ ET",
        ] {
            let page = render(&unpaintable_text(kind, "", content.as_bytes()), &PT);
            assert_eq!(page.gaps.text_runs, 0, "{kind:?}: {content}");
            assert!(inked(&page, 90, 250, 662, 762), "{kind:?}: {content}");
        }
    }
}

#[test]
fn missing_text_keeps_its_advance_and_the_clip_restores() {
    for kind in [MissingText::Font, MissingText::Glyph, MissingText::Type3] {
        let pdf = |content: &str| unpaintable_text(kind, "", content.as_bytes());
        let hidden = render(
            &pdf("BT /F1 50 Tf 700 100 Td (B) Tj /F2 50 Tf [13000 (A)] TJ ET"),
            &PT,
        );
        let placed = render(&pdf("BT /F2 50 Tf 100 100 Td (A) Tj ET"), &PT);
        assert_eq!(hidden.gaps.text_runs, 0, "{kind:?}");
        assert_eq!(hidden.rgba, placed.rgba, "{kind:?}");
        assert!(inked(&hidden, 100, 150, 702, 742), "{kind:?}");
        let restored = render(
            &pdf("q W n BT /F1 50 Tf 100 100 Td (B) Tj ET Q BT /F1 50 Tf 100 100 Td (B) Tj ET"),
            &PT,
        );
        assert_eq!(restored.gaps.text_runs, 1, "{kind:?}");
        let moved = render(&pdf("BT /F1 50 Tf 700 100 Td [(B) 13000 (B)] TJ ET"), &PT);
        assert_eq!(moved.gaps.text_runs, 1, "{kind:?}");
    }
}

#[test]
fn missing_text_bounds_follow_the_text_transforms_and_page_region() {
    for kind in [MissingText::Font, MissingText::Glyph, MissingText::Type3] {
        for (entries, content, expected) in [
            (
                "/CropBox[0 0 200 200]",
                "BT /F1 50 Tf 300 100 Td (B) Tj ET",
                0,
            ),
            (
                "/CropBox[0 0 200 200]/Rotate 90",
                "BT /F1 50 Tf 300 100 Td (B) Tj ET",
                0,
            ),
            (
                "/CropBox[0 0 200 200]/Rotate 270",
                "BT /F1 50 Tf 100 100 Td (B) Tj ET",
                1,
            ),
            ("", "1 0 0 1 700 0 cm BT /F1 50 Tf 0 100 Td (B) Tj ET", 0),
            ("", "BT /F1 50 Tf 0 1 -1 0 700 100 Tm (B) Tj ET", 0),
            ("", "BT /F1 50 Tf 100 900 Td -800 Ts (B) Tj ET", 1),
            ("", "BT /F1 50 Tf 100 100 Td 900 Ts (B) Tj ET", 0),
            ("", "BT /F1 50 Tf -100 Tz -20 100 Td (B) Tj ET", 0),
            ("", "BT /F1 50 Tf -100 Tz 620 100 Td (B) Tj ET", 1),
        ] {
            let page = render(&unpaintable_text(kind, entries, content.as_bytes()), &PT);
            assert_eq!(
                page.gaps.text_runs, expected,
                "{kind:?}: {entries} {content}"
            );
        }
        let pdf = unpaintable_text(
            kind,
            "/CropBox[0 0 200 200]",
            b"BT /F1 50 Tf 300 100 Td (B) Tj ET",
        );
        let media = render(
            &pdf,
            &RasterOptions {
                region: PageRegion::Media,
                ..PT
            },
        );
        assert_eq!(media.gaps.text_runs, 1, "{kind:?}");
    }
}

#[test]
fn missing_text_with_unknown_bounds_is_conservatively_reported() {
    for kind in [MissingText::Font, MissingText::Glyph, MissingText::Type3] {
        for bbox in ["", "/FontBBox[0 0 0 0]"] {
            for (prefix, expected) in [("", 1), ("W n", 0)] {
                let content = format!("{prefix} BT /F1 50 Tf 700 100 Td (B) Tj ET");
                let mut objects = unpaintable_objects(kind, "", content.as_bytes());
                for object in &mut objects[4..=5] {
                    *object = String::from_utf8(std::mem::take(object))
                        .unwrap()
                        .replace("/FontBBox[0 -200 1000 800]", bbox)
                        .into_bytes();
                }
                let page = render(&assemble(objects), &PT);
                assert_eq!(page.gaps.text_runs, expected, "{kind:?} {bbox}: {content}");
            }
        }
    }
}

#[test]
fn an_unmeasured_missing_font_does_not_guess_its_glyph_positions() {
    for (prefix, shown, expected) in [("", "B", 1), ("W n", "B", 0), ("", "", 0)] {
        let content = format!("{prefix} BT /F1 50 Tf 700 100 Td ({shown}) Tj ET");
        let mut objects = unpaintable_objects(MissingText::Font, "", content.as_bytes());
        objects[4] = String::from_utf8(std::mem::take(&mut objects[4]))
            .unwrap()
            .replace("/FirstChar 65/LastChar 66/Widths[1000 1000]", "")
            .into_bytes();
        let page = render(&assemble(objects), &PT);
        assert_eq!(page.gaps.text_runs, expected, "{content}");
    }
}

#[test]
fn missing_type3_bounds_follow_its_font_matrix() {
    for (matrix, clip, expected) in [
        ("0.002 0 0 0.001 2 0", "90 80 70 100", 0),
        ("0.002 0 0 0.001 2 0", "210 80 50 100", 1),
        ("0 0.001 -0.001 0 0 0", "120 80 40 100", 0),
        ("0 0.001 -0.001 0 0 0", "70 110 20 20", 1),
    ] {
        let content = format!("{clip} re W n BT /F1 50 Tf 100 100 Td (B) Tj ET");
        let mut objects = unpaintable_objects(MissingText::Type3, "", content.as_bytes());
        objects[4] = String::from_utf8(std::mem::take(&mut objects[4]))
            .unwrap()
            .replace("0.001 0 0 0.001 0 0", matrix)
            .into_bytes();
        let page = render(&assemble(objects), &PT);
        assert_eq!(page.gaps.text_runs, expected, "{matrix}: {content}");
    }
}

#[test]
fn a_form_box_hides_its_unpaintable_text() {
    for kind in [MissingText::Font, MissingText::Glyph, MissingText::Type3] {
        for (position, expected) in [("100 100", 0), ("20 20", 1)] {
            let content = format!("BT /F1 50 Tf {position} Td (B) Tj ET");
            let mut objects = unpaintable_objects(kind, "", b"/Fm Do");
            objects[2] = format!(
                "<</Type/Page/Parent 2 0 R{A4}\
                /Resources<</XObject<</Fm 10 0 R>>>>/Contents 4 0 R>>"
            )
            .into_bytes();
            objects.push(stream_object(
                &format!(
                    "<</Type/XObject/Subtype/Form\
                /BBox[0 0 80 80]/Resources<</Font<</F1 5 0 R>>>>/Length {}>>",
                    content.len()
                ),
                content.as_bytes(),
            ));
            let page = render(&assemble(objects), &PT);
            assert_eq!(page.gaps.text_runs, expected, "{kind:?}: {content}");
        }
    }
}

#[test]
fn missing_vertical_text_uses_its_cid_descriptor_and_origin() {
    for (position, shown, expected) in [
        ("100 100", "<0042> Tj", 1),
        ("-100 100", "<0042> Tj", 0),
        ("-10 100", "<0042> Tj", 1),
        ("100 900", "<0042> Tj", 0),
        ("100 870", "<0042> Tj", 1),
        ("100 900", "[<0042> 1000 <0042>] TJ", 1),
    ] {
        let content = format!("BT /F1 50 Tf {position} Td {shown} ET");
        let mut objects = unpaintable_objects(MissingText::Font, "", content.as_bytes());
        objects[4] = b"<</Type/Font/Subtype/Type0/BaseFont/UnpdfPictographs\
            /Encoding/Identity-V/DescendantFonts[10 0 R]>>"
            .to_vec();
        objects.push(
            b"<</Type/Font/Subtype/CIDFontType2/BaseFont/UnpdfPictographs\
            /CIDSystemInfo<</Registry(Adobe)/Ordering(Identity)/Supplement 0>>\
            /FontDescriptor 6 0 R/DW 1000/DW2[880 -1000]>>"
                .to_vec(),
        );
        let page = render(&assemble(objects), &PT);
        assert_eq!(page.gaps.text_runs, expected, "{content}");
    }
}

#[test]
fn a_missing_stroked_glyph_can_reach_past_its_font_box() {
    for kind in [MissingText::Font, MissingText::Glyph, MissingText::Type3] {
        for (mode, expected) in [(0, 0), (1, 1), (2, 1), (5, 1), (6, 1)] {
            let content = format!("100 w BT /F1 50 Tf {mode} Tr 620 100 Td (B) Tj ET");
            let page = render(&unpaintable_text(kind, "", content.as_bytes()), &PT);
            let expected = if matches!(kind, MissingText::Type3) {
                0
            } else {
                expected
            };
            assert_eq!(page.gaps.text_runs, expected, "{kind:?}: {content}");
        }
    }
}

#[test]
fn an_inherited_font_keeps_the_scope_where_it_was_selected() {
    for kind in [MissingText::Font, MissingText::Glyph, MissingText::Type3] {
        for (selected_bbox, decoy_bbox, expected) in [
            ("0 -200 1000 800", "10000 -200 11000 800", 1),
            ("10000 -200 11000 800", "0 -200 1000 800", 0),
        ] {
            let mut objects = unpaintable_objects(kind, "", b"BT /F1 50 Tf ET /Fm Do");
            objects[2] = format!(
                "<</Type/Page/Parent 2 0 R{A4}/Resources\
                <</Font<</F1 5 0 R>>/XObject<</Fm 10 0 R>>>>/Contents 4 0 R>>"
            )
            .into_bytes();
            let content = b"BT 100 100 Td (B) Tj ET";
            objects.push(stream_object(
                &format!(
                    "<</Type/XObject/Subtype/Form\
                /BBox[0 0 595 842]/Resources<</Font<</F1 11 0 R>>>>/Length {}>>",
                    content.len()
                ),
                content,
            ));
            let decoy_font = String::from_utf8(objects[4].clone())
                .unwrap()
                .replace("/FontDescriptor 6 0 R", "/FontDescriptor 12 0 R")
                .replace("0 -200 1000 800", decoy_bbox)
                .into_bytes();
            let decoy_descriptor = String::from_utf8(objects[5].clone())
                .unwrap()
                .replace("0 -200 1000 800", decoy_bbox)
                .into_bytes();
            objects.extend([decoy_font, decoy_descriptor]);
            for object in &mut objects[4..=5] {
                *object = String::from_utf8(std::mem::take(object))
                    .unwrap()
                    .replace("0 -200 1000 800", selected_bbox)
                    .into_bytes();
            }
            let page = render(&assemble(objects), &PT);
            assert_eq!(
                page.gaps.text_runs, expected,
                "{kind:?}: {selected_bbox} / {decoy_bbox}"
            );
        }
    }
}

#[test]
fn missing_clipping_glyphs_cannot_silently_leave_the_old_clip() {
    for kind in [MissingText::Font, MissingText::Glyph] {
        for mode in [4, 5, 6, 7] {
            for (position, expected) in [("700 100", 0), ("100 100", 1)] {
                let content = format!(
                    "BT /F1 50 Tf {mode} Tr {position} Td (B) Tj ET \
                    1 0 0 rg 0 0 595 842 re f"
                );
                let page = render(&unpaintable_text(kind, "", content.as_bytes()), &PT);
                assert_eq!(page.gaps.text_runs, expected, "{kind:?}: {content}");
                assert_eq!(px(&page, 120, 842 - 120), WHITE, "{kind:?}: {content}");
            }
        }
    }
}

#[test]
fn known_clipping_glyphs_still_show_after_hidden_missing_ones() {
    for (clip, shown, inside) in [
        ("90 80 55 100", "(AB) Tj", 120),
        ("180 80 70 100", "[(B) -1000 (A)] TJ", 220),
    ] {
        let content = format!(
            "{clip} re W n BT /F1 50 Tf 7 Tr 100 100 Td {shown} ET \
            1 0 0 rg 0 0 595 842 re f"
        );
        let page = render(
            &unpaintable_text(MissingText::Glyph, "", content.as_bytes()),
            &PT,
        );
        assert_eq!(page.gaps.text_runs, 0, "{content}");
        assert_eq!(px(&page, inside, 842 - 120), RED, "{content}");
        assert_eq!(px(&page, 300, 842 - 120), WHITE, "{content}");
    }
}

#[test]
fn a_space_in_a_clipping_mode_leaves_an_empty_clip() {
    let content = b"BT /F1 50 Tf 7 Tr 100 100 Td ( ) Tj ET 1 0 0 rg 0 0 595 842 re f";
    let page = render(&unpaintable_text(MissingText::Glyph, "", content), &PT);
    assert_eq!(page.gaps.text_runs, 0);
    assert_eq!(px(&page, 120, 842 - 120), WHITE);
}

#[test]
fn text_clipping_does_not_disappear_with_a_temporary_soft_mask() {
    for kind in [MissingText::Font, MissingText::Glyph] {
        for (mode, expected) in [(0, 0), (4, 1), (5, 1), (6, 1), (7, 1)] {
            let content = format!(
                "/Mk gs BT /F1 50 Tf {mode} Tr 100 100 Td (B) Tj ET \
                /Off gs 1 0 0 rg 0 0 595 842 re f"
            );
            let mut objects = unpaintable_objects(kind, "", content.as_bytes());
            objects[2] = format!(
                "<</Type/Page/Parent 2 0 R{A4}/Resources\
                <</Font<</F1 5 0 R>>/ExtGState<</Mk<</SMask\
                <</S/Alpha/G 10 0 R>>>>/Off<</SMask/None>>>>>>/Contents 4 0 R>>"
            )
            .into_bytes();
            objects.push(stream_object(
                "<</Type/XObject/Subtype/Form/BBox[0 0 595 842]\
                /Group<</S/Transparency>>/Length 0>>",
                b"",
            ));
            let page = render(&assemble(objects), &PT);
            assert_eq!(page.gaps.text_runs, expected, "{kind:?}: {content}");
            let pixel = if mode == 0 { RED } else { WHITE };
            assert_eq!(px(&page, 120, 842 - 120), pixel, "{kind:?}: {content}");
        }
    }
}

#[test]
fn visible_type3_glyph_procedures_ignore_the_text_rendering_mode() {
    for mode in [0, 1, 2, 4, 5, 6] {
        let content = format!(
            "BT /F1 50 Tf {mode} Tr 100 100 Td (A) Tj ET \
            1 0 0 rg 300 100 20 20 re f"
        );
        let page = render(
            &unpaintable_text(MissingText::Type3, "", content.as_bytes()),
            &PT,
        );
        assert_eq!(page.gaps.text_runs, 0, "{content}");
        assert_eq!(px(&page, 120, 842 - 120), [0, 0, 0], "{content}");
        assert_eq!(px(&page, 310, 842 - 110), RED, "{content}");
    }
}

#[test]
fn invisible_type3_glyphs_advance_without_painting_or_reporting_gaps() {
    for mode in [3, 7] {
        let content = format!(
            "BT /F1 50 Tf {mode} Tr 100 100 Td (AB) Tj 0 Tr (A) Tj ET \
            1 0 0 rg 300 100 20 20 re f"
        );
        let page = render(
            &unpaintable_text(MissingText::Type3, "", content.as_bytes()),
            &PT,
        );
        assert_eq!(page.gaps.text_runs, 0, "{content}");
        assert_eq!(px(&page, 120, 842 - 120), WHITE, "{content}");
        assert_eq!(px(&page, 220, 842 - 120), [0, 0, 0], "{content}");
        assert_eq!(px(&page, 310, 842 - 110), RED, "{content}");
    }
}

/// `SQUARE_TTF` as a simple font whose codes 32 and 33 select the glyph that has no outline;
/// `/ToUnicode` gives `texts` for them (none: the encoding's own space).
fn blank_glyph_page(texts: &[(u32, &str)], content: &str) -> RasteredPage {
    let widths = format!("250{} 1000", " 0".repeat(32));
    let mut extra = vec![
        b"<</Type/FontDescriptor/FontName/UnpdfSquare/Flags 32/FontBBox[0 0 1000 800]\
           /ItalicAngle 0/Ascent 800/Descent -200/CapHeight 800/StemV 80/FontFile2 7 0 R>>"
            .to_vec(),
        font_file("", SQUARE_TTF),
    ];
    let to_unicode_entry = if texts.is_empty() {
        ""
    } else {
        extra.push(to_unicode(1, texts));
        "/ToUnicode 8 0 R"
    };
    let font = format!(
        "<</Type/Font/Subtype/TrueType/BaseFont/UnpdfSquare/FirstChar 32/LastChar 65\
          /Widths[{widths}]/Encoding<</BaseEncoding/WinAnsiEncoding/Differences[33/space]>>\
          /FontDescriptor 6 0 R{to_unicode_entry}>>"
    );
    render(&font_page(&font, extra, content.as_bytes()), &PT)
}

#[test]
fn a_glyph_without_an_outline_is_reported_unless_its_text_is_blank() {
    for (texts, prefix, mode, position, expected) in [
        (&[][..], "", 0, "100 100", 0),
        (&[(32, " ")], "", 0, "100 100", 0),
        (&[(32, " \u{a0}")], "", 0, "100 100", 0),
        (&[(32, "\u{200b}")], "", 0, "100 100", 0),
        (&[(32, "\u{ad}")], "", 0, "100 100", 0),
        (&[(32, "\u{200d}\u{fe0f}\u{e0001}")], "", 0, "100 100", 0),
        (&[(32, "\u{1}")], "", 0, "100 100", 0),
        (&[(32, "X")], "", 0, "100 100", 1),
        (&[(32, "X ")], "", 0, "100 100", 1),
        (&[(32, "X")], "", 3, "100 100", 0),
        (&[(32, "X")], "", 7, "100 100", 1),
        (&[(32, "X")], "W n", 0, "100 100", 0),
        (&[(32, "X")], "", 0, "700 100", 0),
        (&[(32, "X")], "", 0, "580 100", 1),
    ] {
        let content = format!("{prefix} BT /F1 50 Tf {mode} Tr {position} Td ( ) Tj ET");
        let page = blank_glyph_page(texts, &content);
        assert_eq!(page.gaps.text_runs, expected, "{texts:?}: {content}");
    }
    for (texts, shown, expected) in [
        (&[(32, "X")][..], "[( ) 13000 ( )] TJ", 1),
        (&[(32, " "), (33, "X")], "( !) Tj", 1),
    ] {
        let content = format!("BT /F1 50 Tf 100 100 Td {shown} ET");
        let page = blank_glyph_page(texts, &content);
        assert_eq!(page.gaps.text_runs, expected, "{texts:?}: {content}");
    }
    let page = blank_glyph_page(
        &[(32, "X")],
        "BT /F1 50 Tf 100 100 Td [( A) -1000 ( )] TJ ET",
    );
    assert_eq!(page.gaps.text_runs, 1, "a run is counted once");
    assert!(inked(&page, 120, 150, 842 - 140, 842 - 100), "A is painted");
}

/// The `.notdef` of `SQUARE_TTF`, which has no outline and no character in its `cmap`, under
/// `Identity-H`.
const UNREAD_NOTDEF: &str = "<0000>";

/// Its space, which has no outline and the character its `cmap` gives.
const SPACE: &str = "<0001>";

/// `SQUARE_TTF` as an `Identity-H` font whose glyphs are `dw` wide, with `/ToUnicode` giving
/// `texts` to its codes (none: no `/ToUnicode`).
fn identity_square_page(dw: u32, texts: &[(u32, &str)], content: &str) -> RasteredPage {
    let mut extra = vec![
        format!(
            "<</Type/Font/Subtype/CIDFontType2/BaseFont/UnpdfSquare\
              /CIDSystemInfo<</Registry(Adobe)/Ordering(Identity)/Supplement 0>>\
              /FontDescriptor 7 0 R/DW {dw}/CIDToGIDMap/Identity>>"
        )
        .into_bytes(),
        b"<</Type/FontDescriptor/FontName/UnpdfSquare/Flags 4/FontBBox[0 0 1000 800]\
           /ItalicAngle 0/Ascent 800/Descent -200/CapHeight 800/StemV 80/FontFile2 8 0 R>>"
            .to_vec(),
        font_file("", SQUARE_TTF),
    ];
    let to_unicode_entry = if texts.is_empty() {
        ""
    } else {
        extra.push(to_unicode(2, texts));
        "/ToUnicode 9 0 R"
    };
    let font = format!(
        "<</Type/Font/Subtype/Type0/BaseFont/UnpdfSquare/Encoding/Identity-H\
          /DescendantFonts[6 0 R]{to_unicode_entry}>>"
    );
    render(&font_page(&font, extra, content.as_bytes()), &PT)
}

#[test]
fn a_glyph_without_an_outline_whose_code_does_not_decode_is_reported() {
    let space_only = [(1, " ")];
    for (dw, texts, shown, mode, expected) in [
        (1000, &[][..], SPACE, 0, 0),
        (1000, &[], UNREAD_NOTDEF, 0, 1),
        (1000, &[], UNREAD_NOTDEF, 3, 0),
        (1000, &space_only, UNREAD_NOTDEF, 0, 1),
        (0, &[], UNREAD_NOTDEF, 0, 1),
        (0, &space_only, UNREAD_NOTDEF, 0, 1),
        (0, &space_only, SPACE, 0, 0),
    ] {
        let content = format!("BT /F1 50 Tf {mode} Tr 100 100 Td {shown} Tj ET");
        let page = identity_square_page(dw, texts, &content);
        assert_eq!(
            page.gaps.text_runs, expected,
            "/DW {dw}, {texts:?}: {content}"
        );
    }
}

/// A page showing `shown` in a composite font under `encoding`, a CIDFontType2 of the Adobe-Korea1
/// collection with `cid_font` added to its dictionary and `descriptor` to its descriptor.
fn korean_font_page(
    encoding: &str,
    cid_font: &str,
    descriptor: &str,
    extra: Vec<Vec<u8>>,
    shown: &str,
    fallback_fonts: Vec<FallbackFont>,
) -> RasteredPage {
    let font = format!(
        "<</Type/Font/Subtype/Type0/BaseFont/Gothic/Encoding/{encoding}/DescendantFonts[6 0 R]>>"
    );
    let mut objects = vec![
        format!(
            "<</Type/Font/Subtype/CIDFontType2/BaseFont/Gothic\
              /CIDSystemInfo<</Registry(Adobe)/Ordering(Korea1)/Supplement 1>>\
              /FontDescriptor 7 0 R/DW 1000{cid_font}>>"
        )
        .into_bytes(),
        format!(
            "<</Type/FontDescriptor/FontName/Gothic/Flags 4/FontBBox[0 -200 1000 900]\
              /ItalicAngle 0/Ascent 850/Descent -150/CapHeight 700/StemV 80{descriptor}>>"
        )
        .into_bytes(),
    ];
    objects.extend(extra);
    let content = format!("BT /F1 100 Tf 100 100 Td {shown} Tj ET");
    render(
        &font_page(&font, objects, content.as_bytes()),
        &RasterOptions {
            fallback_fonts,
            ..PT
        },
    )
}

#[test]
fn an_embedded_font_under_a_predefined_cmap_is_drawn_from_its_program() {
    // `A` is CID 34 of Adobe-Korea1 in both encodings, and glyph 2 of the font.
    let mut cid_to_gid = [0u8; 70];
    cid_to_gid[34 * 2 + 1] = 2;
    for (encoding, shown) in [("UniKS-UTF16-H", "<0041>"), ("KSCms-UHC-H", "<41>")] {
        let page = korean_font_page(
            encoding,
            "/CIDToGIDMap 9 0 R",
            "/FontFile2 8 0 R",
            vec![font_file("", SQUARE_TTF), font_file("", &cid_to_gid)],
            shown,
            Vec::new(),
        );
        assert_square_painted(&page);
        assert_eq!(page.substituted_text_runs, 0, "{encoding}");
    }
}

#[test]
fn text_whose_font_is_not_in_the_file_is_drawn_in_a_fallback_font_that_has_it() {
    let page = |shown: &str, fonts: &[&[u8]]| {
        let fonts = fonts.iter().map(|f| FallbackFont::new(*f).unwrap());
        korean_font_page("UniKS-UTF16-H", "", "", vec![], shown, fonts.collect())
    };
    let drawn = page("<0041>", &[SQUARE_TTF]);
    assert_square_painted(&drawn);
    assert_eq!(drawn.substituted_text_runs, 1);

    // A space draws nothing, and takes no font.
    let blank = page("<0020>", &[SQUARE_TTF]);
    assert_eq!((blank.gaps.text_runs, blank.substituted_text_runs), (0, 0));

    // U+AC00 is in neither: the run is painted in part, and both counts say so.
    let part = page("<0041AC00>", &[SQUARE_TTF]);
    assert!(near(px(&part, 150, 842 - 140), [0, 0, 0]));
    assert_eq!((part.gaps.text_runs, part.substituted_text_runs), (1, 1));

    let without = page("<0041>", &[]);
    assert!(near(px(&without, 150, 842 - 140), WHITE));
    assert_eq!(
        (without.gaps.text_runs, without.substituted_text_runs),
        (1, 0)
    );
}

#[test]
fn a_fallback_font_must_be_a_font() {
    assert!(FallbackFont::new(b"not a font".as_slice()).is_err());
    assert!(FallbackFont::new(without_cmap()).is_err());
}

/// `SQUARE_TTF` without its `cmap`: nothing in it says what character a glyph is.
fn without_cmap() -> Vec<u8> {
    let mut font = SQUARE_TTF.to_vec();
    let at = font.windows(4).position(|w| w == b"cmap").unwrap();
    font[at..at + 4].copy_from_slice(b"cmaq");
    font
}

#[test]
fn a_glyph_the_font_leaves_empty_is_blank_when_its_character_is_not_known() {
    let font = "<</Type/Font/Subtype/Type0/BaseFont/UnpdfSquare/Encoding/Identity-H\
          /DescendantFonts[6 0 R]>>";
    // Glyph 1 is the font's space, glyph 0 its `.notdef`, and there is no glyph 9.
    for (shown, expected) in [("<000200010002>", 0), ("<00020000>", 1), ("<00020009>", 1)] {
        let extra = vec![
            b"<</Type/Font/Subtype/CIDFontType2/BaseFont/UnpdfSquare\
               /CIDSystemInfo<</Registry(Adobe)/Ordering(Identity)/Supplement 0>>\
               /FontDescriptor 7 0 R/DW 1000>>"
                .to_vec(),
            b"<</Type/FontDescriptor/FontName/UnpdfSquare/Flags 4/FontBBox[0 0 1000 800]\
               /ItalicAngle 0/Ascent 800/Descent -200/CapHeight 800/StemV 80/FontFile2 8 0 R>>"
                .to_vec(),
            font_file("", &without_cmap()),
        ];
        let content = format!("BT /F1 100 Tf 100 100 Td {shown} Tj ET");
        let page = render(&font_page(font, extra, content.as_bytes()), &PT);
        assert!(near(px(&page, 150, 842 - 140), [0, 0, 0]), "{shown}");
        assert_eq!(page.gaps.text_runs, expected, "{shown}");
    }
}

#[test]
fn text_shown_before_any_font_is_reported() {
    for (content, expected) in [
        ("BT 100 100 Td (Hi) Tj ET", 1),
        ("BT 100 100 Td [(Hi) -250 (there)] TJ ET", 1),
        ("BT 100 100 Td (Hi) ' ET", 1),
        ("BT 100 100 Td 0 0 (Hi) \" ET", 1),
        ("BT 100 100 Td (Hi) Tj (Hi) Tj ET", 2),
        ("0 0 10 10 re W n BT 100 100 Td (Hi) Tj ET", 1),
        ("BT 3 Tr 100 100 Td (Hi) Tj ET", 0),
        ("W n BT 100 100 Td (Hi) Tj ET", 0),
        ("BT 100 100 Td () Tj [-250] TJ ET", 0),
        ("BT 100 100 Td (A) Tj /F1 50 Tf (A) Tj ET", 1),
        ("q BT /F1 50 Tf ET Q BT 100 100 Td (A) Tj ET", 1),
        ("BT /F1 50 Tf 100 100 Td (A) Tj ET", 0),
    ] {
        let pdf = unpaintable_text(MissingText::Glyph, "", content.as_bytes());
        let page = render(&pdf, &PT);
        assert_eq!(page.gaps.text_runs, expected, "{content}");
    }
}

#[test]
fn text_shown_before_any_font_in_a_clipping_mode_is_judged_by_the_clip_alone() {
    for (mode, expected) in [(0, 0), (4, 1), (7, 1)] {
        let content = format!("/Mk gs BT {mode} Tr 100 100 Td (B) Tj ET");
        let mut objects = unpaintable_objects(MissingText::Glyph, "", content.as_bytes());
        objects[2] = format!(
            "<</Type/Page/Parent 2 0 R{A4}/Resources\
            <</ExtGState<</Mk<</SMask<</S/Alpha/G 10 0 R>>>>>>>>/Contents 4 0 R>>"
        )
        .into_bytes();
        objects.push(stream_object(
            "<</Type/XObject/Subtype/Form/BBox[0 0 595 842]\
            /Group<</S/Transparency>>/Length 0>>",
            b"",
        ));
        let page = render(&assemble(objects), &PT);
        assert_eq!(page.gaps.text_runs, expected, "{content}");
    }
}

/// A page with `resources` painting `content`, then `extra` as objects from 5.
fn page_with_objects(resources: &str, content: &[u8], extra: Vec<Vec<u8>>) -> Vec<u8> {
    let mut objects = vec![
        b"<</Type/Catalog/Pages 2 0 R>>".to_vec(),
        b"<</Type/Pages/Kids[3 0 R]/Count 1>>".to_vec(),
        format!("<</Type/Page/Parent 2 0 R{A4}/Resources<<{resources}>>/Contents 4 0 R>>")
            .into_bytes(),
        stream_object(&format!("<</Length {}>>", content.len()), content),
    ];
    objects.extend(extra);
    assemble(objects)
}

/// A page showing `content` with `/T0`, a Type 3 font whose glyph `A` paints a square and
/// shows `A` in `/T1`, and so on through `fonts` fonts.
fn type3_chain_pdf(fonts: usize, content: &[u8]) -> Vec<u8> {
    let names: String = (0..fonts).map(|i| format!("/T{i} {} 0 R", 5 + i)).collect();
    let font = |i: usize| {
        format!(
            "<</Type/Font/Subtype/Type3/FontBBox[0 0 1000 1000]\
              /FontMatrix[0.001 0 0 0.001 0 0]/CharProcs<</A {} 0 R>>\
              /Encoding<</Type/Encoding/Differences[65/A]>>\
              /FirstChar 65/LastChar 65/Widths[1000]/Resources<<>>>>",
            5 + fonts + i
        )
        .into_bytes()
    };
    let glyph = |i: usize| {
        let next = if i + 1 < fonts {
            format!("BT /T{} 500 Tf (A) Tj ET", i + 1)
        } else {
            String::new()
        };
        let ops = format!("1000 0 d0 0 0 500 500 re f {next}");
        stream_object(&format!("<</Length {}>>", ops.len()), ops.as_bytes())
    };
    let objects = (0..fonts).map(font).chain((0..fonts).map(glyph)).collect();
    page_with_objects(&format!("/Font<<{names}>>"), content, objects)
}

#[test]
fn a_type3_glyph_past_the_nesting_limit_is_reported() {
    for (fonts, prefix, mode, expected) in [
        (4, "", 0, 0),
        (5, "", 0, 1),
        (5, "W n", 0, 0),
        (5, "", 3, 0),
    ] {
        let content = format!("{prefix} BT /T0 50 Tf {mode} Tr 100 100 Td (A) Tj ET");
        let page = render(&type3_chain_pdf(fonts, content.as_bytes()), &PT);
        assert_eq!(page.gaps.text_runs, expected, "{fonts} fonts: {content}");
    }
}

/// `depth` transparency-group forms, objects `first` on: each paints the next as `/F`, the
/// last paints the page red (and, `cyclic`, itself).
fn form_chain(first: usize, depth: usize, cyclic: bool) -> Vec<Vec<u8>> {
    (0..depth)
        .map(|i| {
            let last = i + 1 == depth;
            let next = if last { first + i } else { first + i + 1 };
            let body = match (last, cyclic) {
                (false, _) => "/F Do",
                (true, false) => "1 0 0 rg 0 0 595 842 re f",
                (true, true) => "1 0 0 rg 0 0 595 842 re f /F Do",
            };
            stream_object(
                &format!(
                    "<</Type/XObject/Subtype/Form/BBox[0 0 595 842]/Group<</S/Transparency>>\
                      /Resources<</XObject<</F {next} 0 R>>>>/Length {}>>",
                    body.len()
                ),
                body.as_bytes(),
            )
        })
        .collect()
}

#[test]
fn forms_nested_past_the_limit_are_reported_not_painted() {
    for (depth, cyclic, expected) in [(32, false, 0), (33, false, 1), (3, true, 0)] {
        let pdf = page_with_objects(
            "/XObject<</F 5 0 R>>",
            b"/F Do",
            form_chain(5, depth, cyclic),
        );
        let page = render(&pdf, &PT);
        assert_eq!(
            page.gaps.undecodable_content_streams, expected,
            "{depth} deep, cyclic {cyclic}"
        );
        assert_eq!(near(px(&page, 300, 400), RED), expected == 0, "{depth}");
    }
}

#[test]
fn forms_nested_past_the_limit_in_a_pattern_cell_or_soft_mask_are_reported() {
    let cell = b"/F Do";
    let pattern = stream_object(
        &format!(
            "<</Type/Pattern/PatternType 1/PaintType 1/TilingType 1/BBox[0 0 595 842]\
              /XStep 595/YStep 842/Resources<</XObject<</F 6 0 R>>>>/Length {}>>",
            cell.len()
        ),
        cell,
    );
    let mut with_pattern = vec![pattern];
    with_pattern.extend(form_chain(6, 33, false));
    let tiled = page_with_objects(
        "/Pattern<</P0 5 0 R>>",
        b"/Pattern cs /P0 scn 0 0 595 842 re f",
        with_pattern,
    );
    let masked = page_with_objects(
        "/ExtGState<</Mk<</SMask<</S/Alpha/G 5 0 R>>>>>>",
        b"/Mk gs 0 0 1 rg 0 0 595 842 re f",
        form_chain(5, 33, false),
    );
    for (kind, pdf) in [("pattern cell", tiled), ("soft mask", masked)] {
        let page = render(&pdf, &PT);
        assert_eq!(page.gaps.undecodable_content_streams, 1, "{kind}");
    }
}

#[test]
fn a_form_cut_by_the_nesting_limit_leaves_its_form_s_pattern_space_alone() {
    let mut forms = form_chain(5, 33, false);
    let body = b"1 0 0 1 200 0 cm /F Do /Pattern cs /P0 scn 0 0 595 842 re f";
    forms[31] = stream_object(
        &format!(
            "<</Type/XObject/Subtype/Form/BBox[0 0 595 842]\
              /Resources<</XObject<</F 37 0 R>>>>/Length {}>>",
            body.len()
        ),
        body,
    );
    let pdf = page_with_objects(
        &format!(
            "/XObject<</F 5 0 R>>/Pattern<</P0<</PatternType 2/Shading<</ShadingType 2\
              /ColorSpace/DeviceRGB/Coords[0 0 595 0]/Function {RED_TO_BLUE}\
              /Extend[true true]>>>>>>"
        ),
        b"/F Do",
        forms,
    );
    let page = render(&pdf, &PT);
    assert_eq!(page.gaps.undecodable_content_streams, 1);
    assert!(
        near(px(&page, 300, 400), [127, 0, 128]),
        "{:?}",
        px(&page, 300, 400)
    );
}

const FILLED_GLYPH: &[u8] = b"1000 0 0 -200 1000 800 d1 0 0 1000 800 re f";

const STROKED_GLYPH: &[u8] = b"1000 0 0 -200 1000 800 d1 80 w 0 0 1000 800 re S";

/// A page whose `/P0` is a mesh shading pattern, `/P1` a tiling pattern whose cell fills
/// itself with `/P1`, `/P2` one whose cell paints only forms nested past the limit, and whose
/// `/A` is half-transparent in its fill only, showing `content` with `/F1`, the square font,
/// and `/F2`, a Type 3 font whose `A` is `glyph`.
fn pattern_text_page(content: &str, glyph: &[u8]) -> RasteredPage {
    let mut objects = unpaintable_objects(MissingText::Glyph, "", content.as_bytes());
    objects[2] = format!(
        "<</Type/Page/Parent 2 0 R{A4}/Resources<</Font<</F1 5 0 R/F2 8 0 R>>\
          /ExtGState<</A<</ca 0.5/CA 1>>>>\
          /Pattern<</P0<</PatternType 2/Shading<</ShadingType 4/ColorSpace/DeviceRGB>>>>\
          /P1 10 0 R/P2 11 0 R>>>>/Contents 4 0 R>>"
    )
    .into_bytes();
    objects[8] = stream_object(&format!("<</Length {}>>", glyph.len()), glyph);
    let tiling = |resources: &str, cell: &[u8]| {
        stream_object(
            &format!(
                "<</Type/Pattern/PatternType 1/PaintType 1/TilingType 1/BBox[0 0 10 10]\
                  /XStep 10/YStep 10/Resources<<{resources}>>/Length {}>>",
                cell.len()
            ),
            cell,
        )
    };
    objects.push(tiling(
        "/Pattern<</P1 10 0 R>>",
        b"/Pattern cs /P1 scn 0 0 10 10 re f",
    ));
    objects.push(tiling("/XObject<</F 12 0 R>>", b"/F Do"));
    objects.extend(form_chain(12, 33, false));
    render(&assemble(objects), &PT)
}

#[test]
fn text_in_a_pattern_this_does_not_paint_stays_legible_in_black() {
    for font in ["F1", "F2"] {
        let page = pattern_text_page(
            &format!(
                "1 0 0 rg /Pattern cs /P0 scn BT /{font} 50 Tf 100 100 Td (A) Tj ET 300 300 20 20 re f"
            ),
            FILLED_GLYPH,
        );
        assert_eq!(px(&page, 120, 842 - 120), [0, 0, 0], "{font}");
        assert_eq!(page.gaps.text_runs, 0, "{font}");
        assert_eq!(page.gaps.shadings, 2, "{font}: {:?}", page.gaps);
        assert_eq!(px(&page, 310, 842 - 310), WHITE, "{font}: pattern stays");
    }
    for (font, mode, glyph, edge) in [
        ("F1", "1 Tr", FILLED_GLYPH, 105),
        ("F2", "", STROKED_GLYPH, 100),
    ] {
        let page = pattern_text_page(
            &format!(
                "1 0 0 RG /Pattern CS /P0 SCN 4 w BT /{font} 50 Tf {mode} 100 100 Td (A) Tj ET \
                 300 300 20 20 re S"
            ),
            glyph,
        );
        assert_eq!(px(&page, edge, 842 - 120), [0, 0, 0], "{font}: stroked");
        assert_eq!(px(&page, 120, 842 - 120), WHITE, "{font}: not filled");
        assert_eq!(page.gaps.shadings, 2, "{font}: {:?}", page.gaps);
    }
}

#[test]
fn text_in_a_tiling_pattern_whose_cell_is_not_painted_in_full_stays_legible_in_black() {
    let nested = RasterGaps {
        shadings: 2,
        ..RasterGaps::default()
    };
    let cut_forms = RasterGaps {
        shadings: 1,
        undecodable_content_streams: 1,
        ..RasterGaps::default()
    };
    for (pattern, gaps) in [("P1", nested), ("P2", cut_forms)] {
        for font in ["F1", "F2"] {
            let page = pattern_text_page(
                &format!("1 g /Pattern cs /{pattern} scn BT /{font} 50 Tf 100 100 Td (A) Tj ET"),
                FILLED_GLYPH,
            );
            assert_eq!(px(&page, 120, 842 - 120), [0, 0, 0], "{pattern} {font}");
            assert_eq!(page.gaps, gaps, "{pattern} {font}");
        }
    }
}

#[test]
fn black_text_for_a_pattern_keeps_the_alpha_of_its_fill_or_stroke() {
    let filled = pattern_text_page(
        "/A gs /Pattern cs /P0 scn BT /F1 50 Tf 100 100 Td (A) Tj ET",
        FILLED_GLYPH,
    );
    assert!(near(px(&filled, 120, 842 - 120), [128; 3]), "half black");
    let stroked = pattern_text_page(
        "/A gs /Pattern CS /P0 SCN 4 w BT /F1 50 Tf 1 Tr 100 100 Td (A) Tj ET",
        FILLED_GLYPH,
    );
    assert_eq!(px(&stroked, 105, 842 - 120), [0, 0, 0], "solid black");
}

#[test]
fn a_type3_glyph_in_its_own_color_ignores_a_pattern_it_does_not_use() {
    let page = pattern_text_page(
        "/Pattern cs /P0 scn BT /F2 50 Tf 100 100 Td (A) Tj ET",
        b"1000 0 d0 0 1 0 rg 0 0 500 1000 re f",
    );
    assert!(
        near(px(&page, 110, 842 - 120), [0, 255, 0]),
        "{:?}",
        px(&page, 110, 842 - 120)
    );
    assert!(page.gaps.is_empty(), "{:?}", page.gaps);
}

/// `prefix`, then an 8 x 1 inline stencil mask whose left half marks, drawn with `cm`.
fn inline_stencil(prefix: &str, cm: &str) -> Vec<u8> {
    let mut content = format!("{prefix} q {cm} cm BI /W 8 /H 1 /IM true ID ").into_bytes();
    content.push(0b0000_1111);
    content.extend_from_slice(b" EI Q");
    content
}

#[test]
fn a_stencil_mask_in_a_pattern_this_does_not_paint_is_reported() {
    let glyph = inline_stencil("1000 0 0 -200 1000 800 d1", "2000 0 0 800 0 0");
    let page = pattern_text_page(
        "1 g /Pattern cs /P0 scn BT /F2 50 Tf 100 100 Td (A) Tj ET",
        &glyph,
    );
    assert!(near(px(&page, 125, 842 - 120), [0, 0, 0]), "glyph in black");
    assert!(near(px(&page, 175, 842 - 120), WHITE), "unmarked");
    assert_eq!(page.gaps.text_runs, 0);
    assert_eq!(page.gaps.shadings, 1, "{:?}", page.gaps);
    let content = inline_stencil("0 0 1 rg /Pattern cs /P0 scn", "100 0 0 50 300 300");
    let page = pattern_text_page(std::str::from_utf8(&content).unwrap(), FILLED_GLYPH);
    assert_eq!(
        px(&page, 325, 842 - 325),
        WHITE,
        "outside a glyph: unpainted"
    );
    assert_eq!(page.gaps.shadings, 1, "{:?}", page.gaps);
}

#[test]
fn a_stencil_mask_paints_a_shading_pattern_where_it_marks() {
    let resources = format!(
        "/Resources<</Pattern<</P0<</PatternType 2/Shading<</ShadingType 2/ColorSpace/DeviceRGB\
          /Coords[100 0 300 0]/Function {RED_TO_BLUE}/Extend[true true]>>>>>>>>"
    );
    let content = inline_stencil("1 g /Pattern cs /P0 scn", "400 0 0 100 100 100");
    let page = render(&page_pdf(&resources, A4, &content), &PT);
    for (x, color) in [
        (150, [191, 0, 64]),
        (200, [128, 0, 128]),
        (250, [64, 0, 191]),
        (450, WHITE),
    ] {
        assert!(
            near(px(&page, x, 842 - 150), color),
            "{x}: {:?}",
            px(&page, x, 692)
        );
    }
    assert!(page.gaps.is_empty(), "{:?}", page.gaps);
}

fn annotated_pdf(
    page_entries: &str,
    content: &[u8],
    annots: &str,
    objects: Vec<Vec<u8>>,
) -> Vec<u8> {
    let mut all = vec![
        b"<</Type/Catalog/Pages 2 0 R>>".to_vec(),
        b"<</Type/Pages/Kids[3 0 R]/Count 1>>".to_vec(),
        format!(
            "<</Type/Page/Parent 2 0 R{page_entries}/Annots[{annots}]/Resources<<>>/Contents 4 0 R>>"
        )
        .into_bytes(),
        stream_object(&format!("<</Length {}>>", content.len()), content),
    ];
    all.extend(objects);
    assemble(all)
}

fn annotation(subtype: &str, entries: &str) -> Vec<u8> {
    format!("<</Type/Annot/Subtype/{subtype}{entries}>>").into_bytes()
}

fn appearance(entries: &str, content: &str) -> Vec<u8> {
    stream_object(
        &format!(
            "<</Type/XObject/Subtype/Form{entries}/Length {}>>",
            content.len()
        ),
        content.as_bytes(),
    )
}

const RED_SQUARE: &str = "1 0 0 rg 0 0 10 10 re f";

/// A page of `annotations` (objects 5, 6, ...) followed by the `appearances` they name.
fn annotated_page(annotations: Vec<Vec<u8>>, appearances: Vec<Vec<u8>>) -> RasteredPage {
    let refs: Vec<String> = (5..5 + annotations.len())
        .map(|n| format!("{n} 0 R"))
        .collect();
    let objects = [annotations, appearances].concat();
    render(&annotated_pdf(A4, b"", &refs.join(" "), objects), &PT)
}

#[test]
fn an_annotation_s_appearance_is_fitted_from_its_box_to_its_rect() {
    let page = annotated_page(
        vec![annotation("Stamp", "/Rect[100 100 200 150]/AP<</N 6 0 R>>")],
        vec![appearance("/BBox[10 20 20 25]", "1 0 0 rg 10 20 10 5 re f")],
    );
    for (x, y) in [(101, 693), (198, 740), (101, 740), (198, 693)] {
        assert!(near(px(&page, x, y), RED), "{x},{y}: {:?}", px(&page, x, y));
    }
    for (x, y) in [(98, 720), (202, 720), (150, 690), (150, 744)] {
        assert!(
            near(px(&page, x, y), WHITE),
            "{x},{y}: {:?}",
            px(&page, x, y)
        );
    }
    assert!(page.gaps.is_empty(), "{:?}", page.gaps);
}

#[test]
fn an_appearance_matrix_applies_before_its_box_is_fitted_to_the_rect() {
    let page = annotated_page(
        vec![annotation("Stamp", "/Rect[100 100 150 200]/AP<</N 6 0 R>>")],
        vec![appearance(
            "/BBox[0 0 100 50]/Matrix[0 1 -1 0 0 0]",
            "1 0 0 rg 0 0 50 50 re f 0 0 1 rg 50 0 50 50 re f",
        )],
    );
    assert!(near(px(&page, 125, 842 - 125), RED));
    assert!(near(px(&page, 125, 842 - 175), [0, 0, 255]));
    assert!(near(px(&page, 125, 842 - 205), WHITE));
    assert!(near(px(&page, 125, 842 - 95), WHITE));
    assert!(page.gaps.is_empty(), "{:?}", page.gaps);
}

#[test]
fn the_appearance_state_picks_the_stream_and_a_state_without_one_paints_nothing() {
    let page = annotated_page(
        vec![
            annotation(
                "Widget",
                "/Rect[100 100 150 150]/AS/On/AP<</N<</On 7 0 R/Off 8 0 R>>>>",
            ),
            annotation(
                "Widget",
                "/Rect[300 100 350 150]/AS/Off/AP<</N<</On 7 0 R>>>>",
            ),
        ],
        vec![
            appearance("/BBox[0 0 10 10]", RED_SQUARE),
            appearance("/BBox[0 0 10 10]", "0 0 1 rg 0 0 10 10 re f"),
        ],
    );
    assert!(near(px(&page, 125, 842 - 125), RED));
    assert!(near(px(&page, 325, 842 - 125), WHITE));
    assert!(page.gaps.is_empty(), "{:?}", page.gaps);
}

#[test]
fn hidden_annotations_and_pop_ups_are_not_painted() {
    let page = annotated_page(
        vec![
            annotation("Stamp", "/F 2/Rect[100 100 150 150]/AP<</N 9 0 R>>"),
            annotation("Stamp", "/F 32/Rect[200 100 250 150]/AP<</N 9 0 R>>"),
            annotation("Popup", "/Rect[300 100 350 150]/AP<</N 9 0 R>>"),
            annotation("Stamp", "/F 4/Rect[400 100 450 150]/AP<</N 9 0 R>>"),
        ],
        vec![appearance("/BBox[0 0 10 10]", RED_SQUARE)],
    );
    for x in [125, 225, 325] {
        assert!(near(px(&page, x, 842 - 125), WHITE), "{x}");
    }
    assert!(near(px(&page, 425, 842 - 125), RED));
    assert!(page.gaps.is_empty(), "{:?}", page.gaps);
}

#[test]
fn an_invisible_annotation_is_not_painted_only_when_its_type_is_not_standard() {
    let page = annotated_page(
        vec![
            annotation("Custom", "/F 1/Rect[100 100 150 150]/AP<</N 8 0 R>>"),
            annotation("Custom", "/Rect[200 100 250 150]/AP<</N 8 0 R>>"),
            annotation("Stamp", "/F 1/Rect[300 100 350 150]/AP<</N 8 0 R>>"),
        ],
        vec![appearance("/BBox[0 0 10 10]", RED_SQUARE)],
    );
    assert!(near(px(&page, 125, 842 - 125), WHITE));
    assert!(near(px(&page, 225, 842 - 125), RED));
    assert!(near(px(&page, 325, 842 - 125), RED));
    assert!(page.gaps.is_empty(), "{:?}", page.gaps);
}

#[test]
fn an_isolated_appearance_blends_with_nothing_beneath_it() {
    let blue_multiplied = |group: &str| {
        appearance(
            &format!("/BBox[0 0 10 10]{group}/Resources<</ExtGState<</M<</BM/Multiply>>>>>>"),
            "/M gs 0 0 1 rg 0 0 10 10 re f",
        )
    };
    let page = render(
        &annotated_pdf(
            A4,
            b"1 0 0 rg 0 0 595 842 re f",
            "5 0 R 6 0 R",
            vec![
                annotation("Stamp", "/Rect[100 100 150 150]/AP<</N 7 0 R>>"),
                annotation("Stamp", "/Rect[200 100 250 150]/AP<</N 8 0 R>>"),
                blue_multiplied("/Group<</S/Transparency/I true>>"),
                blue_multiplied("/Group<</S/Transparency>>"),
            ],
        ),
        &PT,
    );
    assert!(near(px(&page, 125, 842 - 125), [0, 0, 255]));
    assert!(near(px(&page, 225, 842 - 125), [0, 0, 0]));
    assert!(page.gaps.is_empty(), "{:?}", page.gaps);
}

#[test]
fn annotations_are_painted_over_the_page_in_a_fresh_graphics_state() {
    let content = b"0 1 0 rg 290 290 120 120 re f \
        q 0 0 100 100 re W n 2 0 0 2 0 0 cm 0 0 1 rg 0 0 297 421 re";
    let page = render(
        &annotated_pdf(
            A4,
            content,
            "5 0 R 7 0 R 9 0 R",
            vec![
                annotation("Stamp", "/Rect[450 450 470 470]/AP<</N 6 0 R>>"),
                appearance("/BBox[0 0 10 10]", "1 0 0 rg 0 0 20 20 re f"),
                annotation("Stamp", "/Rect[300 300 400 400]/AP<</N 8 0 R>>"),
                appearance("/BBox[0 0 10 10]", "Q Q 0 0 10 10 re f"),
                annotation("Stamp", "/Rect[320 320 380 380]/AP<</N 10 0 R>>"),
                appearance("/BBox[0 0 10 10]", RED_SQUARE),
            ],
        ),
        &PT,
    );
    assert!(near(px(&page, 295, 842 - 295), [0, 255, 0]));
    assert!(near(px(&page, 310, 842 - 310), [0, 0, 0]));
    assert!(near(px(&page, 350, 842 - 350), RED));
    assert!(near(px(&page, 460, 842 - 460), RED));
    assert!(near(px(&page, 480, 842 - 480), WHITE));
    assert!(page.gaps.is_empty(), "{:?}", page.gaps);
}

#[test]
fn an_annotation_is_painted_on_a_rotated_page_as_displayed() {
    let page = render(
        &annotated_pdf(
            &format!("{A4}/Rotate 90"),
            b"",
            "5 0 R",
            vec![
                annotation("Stamp", "/Rect[0 0 50 50]/AP<</N 6 0 R>>"),
                appearance("/BBox[0 0 10 10]", RED_SQUARE),
            ],
        ),
        &PT,
    );
    assert_eq!((page.width, page.height), (842, 595));
    assert!(near(px(&page, 25, 25), RED));
    assert!(near(px(&page, 842 - 25, 595 - 25), WHITE));
}

#[cfg(feature = "standard-fonts")]
#[test]
fn a_widget_s_text_is_painted() {
    let page = annotated_page(
        vec![annotation(
            "Widget",
            "/Rect[100 100 300 140]/AP<</N 6 0 R>>",
        )],
        vec![appearance(
            "/BBox[0 0 200 40]/Resources<</Font<</Helv<</Type/Font/Subtype/Type1\
             /BaseFont/Helvetica>>>>>>",
            "BT /Helv 24 Tf 4 10 Td (Name) Tj ET",
        )],
    );
    assert!(inked(&page, 100, 300, 842 - 140, 842 - 100));
    assert!(page.gaps.is_empty(), "{:?}", page.gaps);
}

#[test]
fn an_appearance_that_cannot_be_painted_is_counted() {
    let cases = [
        (
            "a stream that is not there",
            vec![annotation(
                "Stamp",
                "/Rect[100 100 150 150]/AP<</N 99 0 R>>",
            )],
            vec![],
        ),
        (
            "a value that is not a stream",
            vec![annotation("Stamp", "/Rect[100 100 150 150]/AP<</N 5>>")],
            vec![],
        ),
        (
            "states and no /AS",
            vec![annotation(
                "Widget",
                "/Rect[100 100 150 150]/AP<</N<</On 6 0 R>>>>",
            )],
            vec![appearance("/BBox[0 0 10 10]", RED_SQUARE)],
        ),
        (
            "no /BBox",
            vec![annotation("Stamp", "/Rect[100 100 150 150]/AP<</N 6 0 R>>")],
            vec![appearance("", RED_SQUARE)],
        ),
        (
            "a stream that does not decode",
            vec![annotation("Stamp", "/Rect[100 100 150 150]/AP<</N 6 0 R>>")],
            vec![appearance("/BBox[0 0 10 10]/Filter/DCTDecode", RED_SQUARE)],
        ),
        (
            "no /Rect",
            vec![annotation("Stamp", "/AP<</N 6 0 R>>")],
            vec![appearance("/BBox[0 0 10 10]", RED_SQUARE)],
        ),
        (
            "a box too small to scale",
            vec![annotation("Stamp", "/Rect[100 100 150 150]/AP<</N 6 0 R>>")],
            vec![appearance(
                "/BBox[0 0 0.00000000000000000000000000000000000001 1]",
                RED_SQUARE,
            )],
        ),
        (
            "a knockout group",
            vec![annotation("Stamp", "/Rect[100 100 150 150]/AP<</N 6 0 R>>")],
            vec![appearance(
                "/BBox[0 0 10 10]/Group<</S/Transparency/K true>>",
                RED_SQUARE,
            )],
        ),
        (
            "a knockout group inside it",
            vec![annotation("Stamp", "/Rect[100 100 150 150]/AP<</N 6 0 R>>")],
            vec![
                appearance(
                    "/BBox[0 0 10 10]/Resources<</XObject<</Fm 7 0 R>>>>",
                    "/Fm Do",
                ),
                appearance(
                    "/BBox[0 0 10 10]/Group<</S/Transparency/K true>>",
                    RED_SQUARE,
                ),
            ],
        ),
    ];
    for (case, annotations, appearances) in cases {
        let page = annotated_page(annotations, appearances);
        let gaps = RasterGaps {
            annotations: 1,
            ..RasterGaps::default()
        };
        assert_eq!(page.gaps, gaps, "{case}");
        assert!(near(px(&page, 125, 842 - 125), WHITE), "{case}");
    }
}

#[test]
fn a_form_inside_an_appearance_that_does_not_decode_is_lost_content() {
    let page = annotated_page(
        vec![annotation("Stamp", "/Rect[100 100 150 150]/AP<</N 6 0 R>>")],
        vec![
            appearance(
                "/BBox[0 0 10 10]/Resources<</XObject<</Fm 7 0 R>>>>",
                "/Fm Do",
            ),
            stream_object(
                "<</Type/XObject/Subtype/Form/BBox[0 0 10 10]/Filter/DCTDecode/Length 1>>",
                b"x",
            ),
        ],
    );
    let gaps = RasterGaps {
        undecodable_content_streams: 1,
        ..RasterGaps::default()
    };
    assert_eq!(page.gaps, gaps);
}

#[test]
fn an_appearance_with_a_form_nested_past_the_limit_is_counted() {
    let mut objects = vec![annotation("Stamp", "/Rect[100 100 150 150]/AP<</N 6 0 R>>")];
    objects.extend((6..38).map(|n| {
        appearance(
            &format!(
                "/BBox[0 0 10 10]/Resources<</XObject<</Fm {} 0 R>>>>",
                n + 1
            ),
            "/Fm Do",
        )
    }));
    objects.push(appearance("/BBox[0 0 10 10]", RED_SQUARE));
    let page = render(&annotated_pdf(A4, b"", "5 0 R", objects), &PT);
    assert!(near(px(&page, 125, 842 - 125), WHITE));
    let gaps = RasterGaps {
        annotations: 1,
        ..RasterGaps::default()
    };
    assert_eq!(page.gaps, gaps);
}

fn behind_forms(count: usize, first: usize, content: &str) -> Vec<Vec<u8>> {
    let mut forms: Vec<Vec<u8>> = (first..first + count - 1)
        .map(|n| {
            appearance(
                &format!(
                    "/BBox[0 0 10 10]/Resources<</XObject<</Fm {} 0 R>>>>",
                    n + 1
                ),
                "/Fm Do",
            )
        })
        .collect();
    forms.push(appearance("/BBox[0 0 10 10]", content));
    forms
}

#[test]
fn a_pattern_or_soft_mask_in_an_appearance_with_a_form_past_the_limit_is_counted() {
    let cell = "/Fm Do";
    let pattern = stream_object(
        &format!(
            "<</PatternType 1/PaintType 1/TilingType 1/BBox[0 0 10 10]/XStep 10/YStep 10\
             /Resources<</XObject<</Fm 8 0 R>>>>/Length {}>>",
            cell.len()
        ),
        cell.as_bytes(),
    );
    let group = appearance(
        "/BBox[0 0 10 10]/Group<</S/Transparency>>/Resources<</XObject<</Fm 8 0 R>>>>",
        cell,
    );
    let cases = [
        (
            "/Pattern<</P 7 0 R>>",
            "/Pattern cs /P scn 0 0 10 10 re f",
            pattern,
            behind_forms(33, 8, RED_SQUARE),
        ),
        (
            "/ExtGState<</M<</SMask<</S/Alpha/G 7 0 R>>>>>>",
            "/M gs 1 0 0 rg 0 0 10 10 re f",
            group,
            behind_forms(33, 8, "0 0 10 10 re f"),
        ),
    ];
    for (resources, content, painter, forms) in cases {
        let mut objects = vec![
            annotation("Stamp", "/Rect[100 100 150 150]/AP<</N 6 0 R>>"),
            appearance(
                &format!("/BBox[0 0 10 10]/Resources<<{resources}>>"),
                content,
            ),
            painter,
        ];
        objects.extend(forms);
        let page = render(&annotated_pdf(A4, b"", "5 0 R", objects), &PT);
        assert!(near(px(&page, 125, 842 - 125), WHITE), "{resources}");
        let gaps = RasterGaps {
            annotations: 1,
            ..RasterGaps::default()
        };
        assert_eq!(page.gaps, gaps, "{resources}");
    }
}

#[test]
fn an_isolated_form_inside_an_appearance_blends_with_nothing_beneath_it() {
    let blue_multiplied = |group: &str| {
        appearance(
            &format!("/BBox[0 0 10 10]{group}/Resources<</ExtGState<</M<</BM/Multiply>>>>>>"),
            "/M gs 0 0 1 rg 0 0 10 10 re f",
        )
    };
    let page = render(
        &annotated_pdf(
            A4,
            b"1 0 0 rg 0 0 595 842 re f",
            "5 0 R 6 0 R",
            vec![
                annotation("Stamp", "/Rect[100 100 150 150]/AP<</N 7 0 R>>"),
                annotation("Stamp", "/Rect[200 100 250 150]/AP<</N 8 0 R>>"),
                appearance(
                    "/BBox[0 0 10 10]/Resources<</XObject<</Fm 9 0 R>>>>",
                    "/Fm Do",
                ),
                appearance(
                    "/BBox[0 0 10 10]/Resources<</XObject<</Fm 10 0 R>>>>",
                    "/Fm Do",
                ),
                blue_multiplied("/Group<</S/Transparency/I true>>"),
                blue_multiplied("/Group<</S/Transparency>>"),
            ],
        ),
        &PT,
    );
    assert!(near(px(&page, 125, 842 - 125), [0, 0, 255]));
    assert!(near(px(&page, 225, 842 - 125), [0, 0, 0]));
    assert!(page.gaps.is_empty(), "{:?}", page.gaps);
}

#[test]
fn an_annotation_blend_mode_of_pdf_2_0_is_counted_unless_normal() {
    let page = annotated_page(
        vec![
            annotation("Stamp", "/BM/Multiply/Rect[100 100 150 150]/AP<</N 9 0 R>>"),
            annotation(
                "Stamp",
                "/BM[/Unknown/Screen]/Rect[200 100 250 150]/AP<</N 9 0 R>>",
            ),
            annotation("Stamp", "/BM/Normal/Rect[300 100 350 150]/AP<</N 9 0 R>>"),
            annotation(
                "Stamp",
                "/BM/Compatible/Rect[400 100 450 150]/AP<</N 9 0 R>>",
            ),
        ],
        vec![appearance("/BBox[0 0 10 10]", RED_SQUARE)],
    );
    for (x, color) in [(125, WHITE), (225, WHITE), (325, RED), (425, RED)] {
        assert!(near(px(&page, x, 842 - 125), color), "{x}");
    }
    let gaps = RasterGaps {
        annotations: 2,
        ..RasterGaps::default()
    };
    assert_eq!(page.gaps, gaps);
}

#[test]
fn a_knockout_soft_mask_in_an_appearance_is_counted() {
    let page = annotated_page(
        vec![annotation("Stamp", "/Rect[100 100 150 150]/AP<</N 6 0 R>>")],
        vec![
            appearance(
                "/BBox[0 0 10 10]/Resources<</ExtGState<</M<</SMask<</S/Alpha/G 7 0 R>>>>>>>>",
                "/M gs 0 0 1 rg 0 0 10 10 re f",
            ),
            appearance(
                "/BBox[0 0 10 10]/Group<</S/Transparency/K true>>\
                 /Resources<</ExtGState<</H<</ca 0.5>>>>>>",
                "/H gs 0 0 10 10 re f 0 0 10 10 re f",
            ),
        ],
    );
    let gaps = RasterGaps {
        annotations: 1,
        ..RasterGaps::default()
    };
    assert_eq!(page.gaps, gaps);
}

#[test]
fn a_form_that_does_not_decode_is_counted_once_wherever_it_is_painted() {
    let bad = stream_object(
        "<</Type/XObject/Subtype/Form/BBox[0 0 10 10]/Filter/DCTDecode/Length 1>>",
        b"x",
    );
    let cell = "/Bad Do";
    let pattern = stream_object(
        &format!(
            "<</PatternType 1/PaintType 1/TilingType 1/BBox[0 0 10 10]/XStep 10/YStep 10\
             /Resources<</XObject<</Bad 9 0 R>>>>/Length {}>>",
            cell.len()
        ),
        cell.as_bytes(),
    );
    let pdf = assemble(vec![
        b"<</Type/Catalog/Pages 2 0 R>>".to_vec(),
        b"<</Type/Pages/Kids[3 0 R]/Count 1>>".to_vec(),
        format!(
            "<</Type/Page/Parent 2 0 R{A4}/Annots[5 0 R 6 0 R 6 0 R]\
             /Resources<</XObject<</Bad 9 0 R>>>>/Contents 4 0 R>>"
        )
        .into_bytes(),
        stream_object("<</Length 7>>", b"/Bad Do"),
        annotation("Stamp", "/Rect[100 100 150 150]/AP<</N 7 0 R>>"),
        annotation("Stamp", "/Rect[200 100 250 150]/AP<</N 8 0 R>>"),
        appearance(
            "/BBox[0 0 10 10]/Resources<</XObject<</Bad 9 0 R>>>>",
            "/Bad Do",
        ),
        appearance(
            "/BBox[0 0 10 10]/Resources<</Pattern<</P 10 0 R>>>>",
            "/Pattern cs /P scn 0 0 10 10 re f",
        ),
        bad,
        pattern,
    ]);
    let page = render(&pdf, &PT);
    let gaps = RasterGaps {
        undecodable_content_streams: 1,
        ..RasterGaps::default()
    };
    assert_eq!(page.gaps, gaps);
}

#[test]
fn a_group_inside_an_appearance_that_is_not_isolated_and_needs_a_layer_is_counted() {
    let multiplied = |isolated: &str| {
        appearance(
            &format!(
                "/BBox[0 0 10 10]/Group<</S/Transparency/I {isolated}>>\
                 /Resources<</ExtGState<</M<</BM/Multiply>>>>>>"
            ),
            "/M gs 0 0 1 rg 0 0 10 10 re f",
        )
    };
    let half = |form: u32| {
        appearance(
            &format!(
                "/BBox[0 0 10 10]/Resources<</ExtGState<</H<</ca 0.5>>>>\
                 /XObject<</Fm {form} 0 R>>>>"
            ),
            "/H gs /Fm Do",
        )
    };
    let page = render(
        &annotated_pdf(
            A4,
            b"1 0 0 rg 0 0 595 842 re f",
            "5 0 R 6 0 R",
            vec![
                annotation("Stamp", "/Rect[100 100 150 150]/AP<</N 7 0 R>>"),
                annotation("Stamp", "/Rect[200 100 250 150]/AP<</N 8 0 R>>"),
                half(9),
                half(10),
                multiplied("false"),
                multiplied("true"),
            ],
        ),
        &PT,
    );
    assert!(near(px(&page, 125, 842 - 125), RED));
    assert!(near(px(&page, 225, 842 - 125), [128, 0, 127]));
    let gaps = RasterGaps {
        annotations: 1,
        ..RasterGaps::default()
    };
    assert_eq!(page.gaps, gaps);
}

#[test]
fn an_annotation_blend_mode_array_is_counted_unread() {
    let names = "/Unknown".repeat(2000);
    let long = annotation(
        "Stamp",
        &format!("/BM[{names}/Multiply]/Rect[100 100 150 150]/AP<</N 7 0 R>>"),
    );
    let normal = annotation("Stamp", "/BM[/Normal]/Rect[200 100 250 150]/AP<</N 7 0 R>>");
    let refs = format!("{}6 0 R", "5 0 R ".repeat(1000));
    let page = render(
        &annotated_pdf(
            A4,
            b"",
            &refs,
            vec![long, normal, appearance("/BBox[0 0 10 10]", RED_SQUARE)],
        ),
        &PT,
    );
    assert!(near(px(&page, 225, 842 - 125), WHITE));
    let gaps = RasterGaps {
        annotations: 1001,
        ..RasterGaps::default()
    };
    assert_eq!(page.gaps, gaps);
}

#[test]
fn a_shading_a_form_writes_inline_is_painted_though_the_page_names_another_alike() {
    let axial = |rgb: &str| {
        format!(
            "<</ShadingType 2/ColorSpace/DeviceRGB/Coords[0 0 1 0]/Extend[true true]\
             /Function<</FunctionType 2/Domain[0 1]/C0[{rgb}]/C1[{rgb}]/N 1>>>>"
        )
    };
    let red = axial("1 0 0");
    let content = b"/Pattern cs /P scn 0 0 595 842 re f /Sh sh /A Do /B Do";
    let form = |bbox: &str, resources: String, content: &str| {
        stream_object(
            &format!(
                "<</Type/XObject/Subtype/Form/BBox[{bbox}]/Resources<<{resources}>>/Length {}>>",
                content.len()
            ),
            content.as_bytes(),
        )
    };
    let pdf = assemble(vec![
        b"<</Type/Catalog/Pages 2 0 R>>".to_vec(),
        b"<</Type/Pages/Kids[3 0 R]/Count 1>>".to_vec(),
        format!(
            "<</Type/Page/Parent 2 0 R{A4}/Resources<</Shading<</Sh 5 0 R>>/Pattern<</P 6 0 R>>\
             /XObject<</A 7 0 R/B 8 0 R>>>>/Contents 4 0 R>>"
        )
        .into_bytes(),
        stream_object(&format!("<</Length {}>>", content.len()), content),
        axial("0 0 1").into_bytes(),
        b"<</PatternType 2/Shading 5 0 R>>".to_vec(),
        form("0 0 50 50", format!("/Shading<</Sh {red}>>"), "/Sh sh"),
        form(
            "100 0 150 50",
            format!("/Pattern<</P<</PatternType 2/Shading {red}>>>>"),
            "/Pattern cs /P scn 100 0 50 50 re f",
        ),
    ]);
    let page = render(&pdf, &PT);
    assert!(
        near(px(&page, 25, 842 - 25), RED),
        "{:?}",
        px(&page, 25, 842 - 25)
    );
    assert!(
        near(px(&page, 125, 842 - 25), RED),
        "{:?}",
        px(&page, 125, 842 - 25)
    );
    assert!(near(px(&page, 300, 400), [0, 0, 255]));
}

#[test]
fn annotations_past_the_first_4096_entries_are_counted_unread() {
    let long = "A".repeat(10_000);
    let refs = format!("{}6 0 R", "5 0 R ".repeat(5000));
    let page = render(
        &annotated_pdf(
            A4,
            b"",
            &refs,
            vec![
                annotation(
                    "Widget",
                    &format!("/Rect[100 100 150 150]/AS/{long}/AP<</N<</{long}B 7 0 R>>>>"),
                ),
                annotation("Stamp", "/Rect[200 100 250 150]/AP<</N 7 0 R>>"),
                appearance("/BBox[0 0 10 10]", RED_SQUARE),
            ],
        ),
        &PT,
    );
    assert!(near(px(&page, 225, 842 - 125), WHITE));
    let gaps = RasterGaps {
        annotations: 5001 - 4096,
        ..RasterGaps::default()
    };
    assert_eq!(page.gaps, gaps);
}

#[test]
fn an_annotation_with_nothing_to_show_is_not_a_gap() {
    let page = annotated_page(
        vec![
            annotation("Link", "/Rect[100 100 150 150]/Border[0 0 0]"),
            annotation("Stamp", "/Rect[0 0 0 0]/AP<</N 14 0 R>>"),
            annotation("Stamp", "/Rect[200 100 250 150]/AP<</N 12 0 R>>"),
            annotation("Stamp", "/Rect[300 100 350 150]/AP<</N 13 0 R>>"),
            annotation("Stamp", "/Rect[400 100 450 150]/AP<</D 11 0 R>>"),
            annotation("Stamp", "/Rect[100 200 150 250]"),
        ],
        vec![
            appearance("/BBox[0 0 10 10]", RED_SQUARE),
            appearance("/BBox[0 0 0 0]", RED_SQUARE),
            appearance("/BBox[0 0 10 10]/Matrix[0 0 0 0 0 0]", RED_SQUARE),
            appearance(
                "/BBox[0 0 10 10]/Resources<</XObject<</Fm 15 0 R>>>>",
                "/Fm Do",
            ),
            stream_object(
                "<</Type/XObject/Subtype/Form/BBox[0 0 10 10]/Filter/DCTDecode/Length 1>>",
                b"x",
            ),
        ],
    );
    assert!(page.rgba.chunks(4).all(|p| p[..3] == WHITE));
    assert!(page.gaps.is_empty(), "{:?}", page.gaps);
}

#[test]
fn annotations_past_the_bound_are_counted_and_not_painted() {
    let mut objects = vec![appearance("/BBox[0 0 10 10]", RED_SQUARE)];
    objects.extend((0..4097).map(|i| {
        let x = if i < 4096 { 100 } else { 300 };
        annotation(
            "Stamp",
            &format!("/Rect[{x} 100 {} 150]/AP<</N 5 0 R>>", x + 50),
        )
    }));
    let refs: Vec<String> = (6..6 + 4097).map(|n| format!("{n} 0 R")).collect();
    let page = render(&annotated_pdf(A4, b"", &refs.join(" "), objects), &PT);
    assert!(near(px(&page, 125, 842 - 125), RED));
    assert!(near(px(&page, 325, 842 - 125), WHITE));
    assert_eq!(page.gaps.annotations, 1, "{:?}", page.gaps);
}
