#[cfg(not(feature = "std"))]
use alloc::{string::String, vec::Vec};
use core::mem::size_of;
use core::ops::Range;

use crate::{AttrsOwned, ShapeGlyph};

// NOTEPAD-EXTRA(#436): `crate::HashMap` has no random seed. A text could be made of words that all
// have the same hash, and each would be compared with all others
#[cfg(not(feature = "std"))]
use crate::HashMap;
#[cfg(feature = "std")]
use std::collections::HashMap;

/// Key for caching shape runs.
#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub struct ShapeRunKey {
    pub text: String,
    pub default_attrs: AttrsOwned,
    pub attrs_spans: Vec<(Range<usize>, AttrsOwned)>,
    // NOTEPAD-EXTRA(#436)
    /// A bracket is mirrored if the run is read from right to left.
    pub rtl: bool,
}

/// A helper structure for caching shape runs.
#[derive(Clone, Default)]
pub struct ShapeRunCache {
    age: u64,
    // NOTEPAD-EXTRA(#436)
    /// The sum of `bytes_of` over all items.
    bytes: usize,
    cache: HashMap<ShapeRunKey, (u64, Vec<ShapeGlyph>)>,
}

impl ShapeRunCache {
    // NOTEPAD-EXTRA(#436)
    /// How many bytes of runs are kept at most (ADR-0308).
    pub const MAX_BYTES: usize = 64 * 1024 * 1024;

    // NOTEPAD-EXTRA(#436)
    /// What one item needs, without what the allocator and the free places in the table take.
    fn bytes_of(key: &ShapeRunKey, glyphs: &[ShapeGlyph]) -> usize {
        size_of::<(ShapeRunKey, (u64, Vec<ShapeGlyph>))>()
            + key.text.len()
            + key.attrs_spans.len() * size_of::<(Range<usize>, AttrsOwned)>()
            + glyphs.len() * size_of::<ShapeGlyph>()
    }

    // NOTEPAD-EXTRA(#436)
    /// Forget everything, and give the memory back
    pub fn clear(&mut self) {
        self.bytes = 0;
        self.cache = HashMap::default();
    }

    /// Get cache item, updating age if found
    pub fn get(&mut self, key: &ShapeRunKey) -> Option<&Vec<ShapeGlyph>> {
        self.cache.get_mut(key).map(|(age, glyphs)| {
            *age = self.age;
            &*glyphs
        })
    }

    // NOTEPAD-EXTRA(#436)
    /// Insert cache item with current age
    ///
    /// The item must not be there yet. If there is no room for it, all others are forgotten first.
    /// One that needs more than [`Self::MAX_BYTES`] alone is not kept.
    pub fn insert(&mut self, mut key: ShapeRunKey, mut glyphs: Vec<ShapeGlyph>) {
        key.attrs_spans.shrink_to_fit();
        glyphs.shrink_to_fit();
        let bytes = Self::bytes_of(&key, &glyphs);
        if bytes > Self::MAX_BYTES {
            return;
        }
        if self.bytes + bytes > Self::MAX_BYTES {
            self.clear();
        }
        self.bytes += bytes;
        self.cache.insert(key, (self.age, glyphs));
    }

    /// Remove anything in the cache with an age older than `keep_ages`
    pub fn trim(&mut self, keep_ages: u64) {
        self.cache
            .retain(|_key, (age, _glyphs)| *age + keep_ages >= self.age);
        // NOTEPAD-EXTRA(#436)
        let items = self.cache.iter();
        self.bytes = items
            .map(|(key, (_, glyphs))| Self::bytes_of(key, glyphs))
            .sum();
        // Increase age
        self.age += 1;
    }
}

impl core::fmt::Debug for ShapeRunCache {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_tuple("ShapeRunCache").finish()
    }
}
