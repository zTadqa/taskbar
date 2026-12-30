//! The drawing side of the shell. Containers live in the system compositor, which animates
//! them on its own; what is inside them is painted with Direct2D only when it changes.
pub mod effect;
pub mod gfx;
pub mod glass;
mod pack;
pub use pack::{pack as pack_pixels, unpack_checked};
pub mod painter;
pub mod parts;
pub mod play;
pub mod thumbs;
pub mod veil;

pub use gfx::{Gfx, Layer};
pub use glass::{Backdrop, Glass, GlassStyle, Shape};
pub use painter::{Align, Bitmap, Painter, TextStyle};
pub use thumbs::Thumbs;
