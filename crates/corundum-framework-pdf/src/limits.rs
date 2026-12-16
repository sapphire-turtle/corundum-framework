//! The memory a page's images may ask for while hayro decodes them.
//!
//! [`MAX_INPUT`](crate::MAX_INPUT) bounds what goes in and [`MAX_SIDE`](crate::MAX_SIDE)
//! what comes out; neither says anything about what hayro holds in between. It decodes an
//! image at the size its dictionary declares, however large that is, and a Flate stream at
//! whatever its expansion turns out to be. Both of those allocations happen inside hayro, so
//! a `catch_unwind` around the render cannot catch them — an allocation that fails aborts the
//! process.
//!
//! So the page is walked before it is drawn, and the images it declares are measured against
//! [`MAX_DECODE_PIXELS`]. The check is on the declared sizes, not on the decode: nothing is
//! expanded here, so the walk costs a pass over the page's resource dictionaries.
//!
//! # What the walk does not see
//!
//! It reads the page's resource dictionaries, the `/Parent` chain above them, and the
//! dictionaries a Form XObject carries. Everything else is out of reach, and each of these can
//! still exhaust memory. The list is not exhaustive — it is the paths that were found, not a
//! proof that no other exists:
//!
//! - **Inline images** (`BI ... EI` in a content stream). They carry no dictionary in the
//!   page's resources, so the walk never meets them.
//! - **Annotation appearances.** hayro draws annotations, and a widget's `/AP` form can hold
//!   images of its own; `/Annots` is not walked.
//! - **`/SMask` and `/Mask` sub-images.** They hang off an image dictionary the walk does
//!   read, but `check_stream` looks only at that image's own `/Width` and `/Height` and never
//!   follows to the mask beside it.
//! - **Tiling patterns.** `/Resources /Pattern` is not read, and a pattern's own resources are
//!   not descended.
//! - **`/ExtGState` soft-mask groups** and **Type 3 font `CharProcs`**, both of which can
//!   reach images through resources of their own.
//! - **A stream whose declared size is small but whose expansion is not.** The bound is on
//!   `/Width x /Height`, so a 100 x 100 image whose Flate stream grows to a gigabyte passes
//!   the check and still expands whole. hayro 0.9 offers no way to cap the expansion.
//!
//! A file built to exhaust memory through any of those still aborts the process. Render files
//! you do not trust in a process of their own.

use hayro::hayro_syntax::object::dict::keys::{HEIGHT, PARENT, RESOURCES, SUBTYPE, WIDTH, XOBJECT};
use hayro::hayro_syntax::object::{Dict, Name, ObjRef, Stream};
use hayro::hayro_syntax::page::Page;

use crate::Error;

/// The most pixels one image in a rendered page may declare: 16 Mi pixels, about 64 MB of
/// RGBA8. An image over it is [`Error::TooLarge`].
///
/// The figure is four times [`MAX_SIDE`](crate::MAX_SIDE) squared, so an image no larger than
/// the longest side a render can ever ask for is always allowed, with room for the images a
/// page draws at their own size. It is well under the 200 M pixels `corundum-framework-image`
/// allows by default, which is the crate this one sits beside.
pub const MAX_DECODE_PIXELS: u64 = 16 * 1024 * 1024;

/// How many dictionaries one page walk may enter, so a cycle of `/Parent` or `/Resources`
/// pointers cannot spin here forever.
const MAX_WALKED_DICTS: usize = 4096;

/// Refuse `page` if any image it can reach declares more than [`MAX_DECODE_PIXELS`] pixels.
///
/// Images are found in the page's own `/Resources /XObject` and in those of every dictionary
/// it inherits `/Resources` from, through `/Parent`. A Form XObject's own resources are
/// walked too, so an image inside a form is checked as well. What is not walked is listed on
/// the [module](self) docs.
pub(crate) fn check_page(page: &Page<'_>) -> Result<(), Error> {
    let mut state = Walk {
        seen: Vec::new(),
        budget: MAX_WALKED_DICTS,
    };
    check_dict(page.raw(), &mut state)
}

/// What one page walk carries: the streams already measured, and how far it may still go.
struct Walk {
    seen: Vec<ObjRef>,
    budget: usize,
}

fn check_dict(dict: &Dict<'_>, state: &mut Walk) -> Result<(), Error> {
    if state.budget == 0 {
        return Err(Error::Broken("the page's resources nest too deeply".into()));
    }
    state.budget -= 1;

    // The images this dictionary declares.
    if let Some(x_objects) = dict.get::<Dict<'_>>(XOBJECT) {
        for name in x_objects.keys() {
            let Some(stream) = x_objects.get::<Stream<'_>>(&name) else {
                continue;
            };
            check_stream(&stream, state)?;
        }
    }

    // Inherited resources: a page usually points at a shared one through /Parent.
    if let Some(parents) = dict.get::<Dict<'_>>(PARENT) {
        check_dict(&parents, state)?;
    }

    // Resources this dictionary carries itself, and the ones it inherits.
    if let Some(resources) = dict.get::<Dict<'_>>(RESOURCES) {
        check_dict(&resources, state)?;
    }

    Ok(())
}

fn check_stream(stream: &Stream<'_>, state: &mut Walk) -> Result<(), Error> {
    let dict = stream.dict();

    // Measure each stream once: a form and its images may be reached by more than one path.
    if let Some(id) = dict.obj_id() {
        let id = ObjRef::from(id);
        if state.seen.contains(&id) {
            return Ok(());
        }
        state.seen.push(id);
    }

    let is_form = dict
        .get::<Name<'_>>(SUBTYPE)
        .is_some_and(|name| name.as_ref() == b"Form");

    if is_form {
        // A form carries no pixels of its own; its images live in its resources.
        if let Some(resources) = dict.get::<Dict<'_>>(RESOURCES) {
            check_dict(&resources, state)?;
        }
        return Ok(());
    }

    let width = dict.get::<u32>(WIDTH).unwrap_or(0) as u64;
    let height = dict.get::<u32>(HEIGHT).unwrap_or(0) as u64;
    if width * height > MAX_DECODE_PIXELS {
        return Err(Error::TooLarge);
    }

    Ok(())
}
