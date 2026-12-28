//! What the target in `fuzz/` calls.

use crate::picture::{self, MOST_KEPT, MOST_SIDE};

/// Whatever is sent is refused, or comes out as a PNG within the limits that is taken again as it is.
///
/// # Panics
///
/// When that is not so, which is what the fuzzer looks for.
#[allow(clippy::panic)]
pub fn picture(sent: &[u8]) {
    let Ok(one) = picture::clean(sent) else {
        return;
    };
    assert!(one.width() <= MOST_SIDE && one.height() <= MOST_SIDE);
    assert!(one.png().len() <= MOST_KEPT);
    if one.png().len() <= picture::MOST_BYTES {
        let again = picture::clean(one.png());
        assert_eq!(again.as_ref(), Ok(&one));
    }
}
