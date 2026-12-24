//! Where a page paints its images, from the matrix each is painted under.

mod common;

use common::{assemble, stream_object};
use unpdf::model::{Block, ImagePlacement};
use unpdf::{ParseOptions, PdfParser};

/// One A4-wide page with `extra` in its dictionary and `content`; `Im` is a 100 x 50 image and `Fm` a
/// form that paints it at half the size of its own space.
fn placements(extra: &str, content: &[u8]) -> Vec<ImagePlacement> {
    let image = stream_object(
        "<</Type/XObject/Subtype/Image/Width 100/Height 50/ColorSpace/DeviceGray\
          /BitsPerComponent 8/Length 5000>>",
        &[128; 5000],
    );
    let form = b"q .5 0 0 .5 0 0 cm /Im Do Q";
    let bytes = assemble(vec![
        b"<</Type/Catalog/Pages 2 0 R>>".to_vec(),
        b"<</Type/Pages/Kids[3 0 R]/Count 1>>".to_vec(),
        format!(
            "<</Type/Page/Parent 2 0 R/MediaBox[0 0 595 842]{extra}\
                  /Resources<</XObject<</Im 5 0 R/Fm 6 0 R>>>>/Contents 4 0 R>>"
        )
        .into_bytes(),
        stream_object(&format!("<</Length {}>>", content.len()), content),
        image,
        stream_object(
            &format!(
                "<</Type/XObject/Subtype/Form/BBox[0 0 1 1]\
                      /Resources<</XObject<</Im 5 0 R>>>>/Length {}>>",
                form.len()
            ),
            form,
        ),
    ]);
    let options = ParseOptions {
        extract_resources: true,
        min_image_dimension: 0,
        ..Default::default()
    };
    let doc = PdfParser::from_bytes_with_options(&bytes, options)
        .and_then(|parser| parser.parse())
        .expect("the fixture parses");
    let images: Vec<_> = doc.pages[0]
        .elements
        .iter()
        .filter_map(|block| match block {
            Block::Image {
                pixel_width,
                pixel_height,
                placements,
                ..
            } => Some((*pixel_width, *pixel_height, placements.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(images.len(), 1, "one image, one block");
    assert_eq!((images[0].0, images[0].1), (Some(100), Some(50)));
    images[0].2.clone()
}

fn at(x: f32, y: f32, width: f32, height: f32) -> ImagePlacement {
    ImagePlacement {
        x,
        y,
        width,
        height,
    }
}

#[test]
fn an_image_is_placed_once_for_each_time_it_is_painted() {
    assert_eq!(
        placements(
            "",
            b"q 200 0 0 100 50 700 cm /Im Do Q q 40 0 0 20 500 10 cm /Im Do Q"
        ),
        [at(50.0, 700.0, 200.0, 100.0), at(500.0, 10.0, 40.0, 20.0)]
    );
}

#[test]
fn an_image_in_a_form_is_placed_on_the_page() {
    assert_eq!(
        placements("", b"q 200 0 0 100 50 700 cm /Fm Do Q"),
        [at(50.0, 700.0, 100.0, 50.0)]
    );
}

#[test]
fn a_placement_is_what_clipping_and_the_edge_of_the_page_leave() {
    assert_eq!(
        placements(
            "",
            b"q 60 710 40 30 re W n 200 0 0 100 50 700 cm /Im Do Q q 200 0 0 100 495 -50 cm /Im Do Q"
        ),
        [at(60.0, 710.0, 40.0, 30.0), at(495.0, 0.0, 100.0, 50.0)]
    );
}

#[test]
fn a_placement_is_on_the_page_as_shown() {
    let content = b"q 200 0 0 100 50 700 cm /Im Do Q";
    // Cropped: from the corner of what is shown.
    assert_eq!(
        placements("/CropBox[20 100 500 842]", content),
        [at(30.0, 600.0, 200.0, 100.0)]
    );
    // Turned clockwise, the top of the sheet is its right edge.
    assert_eq!(
        placements("/Rotate 90", content),
        [at(700.0, 345.0, 100.0, 200.0)]
    );
}
