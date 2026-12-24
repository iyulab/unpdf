//! Font decoding utilities for PDF text extraction.
//!
//! Contains ToUnicode CMap parsing, TrueType cmap table parsing,
//! and simple text decoding fallbacks.

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap};

use super::bidi::contains_rtl;
use super::decoded_run::{append, SourceText};
use super::encoding::EncodingMap;

// ---------------------------------------------------------------------------
// Simple text decoding
// ---------------------------------------------------------------------------

/// Simple text decoding fallback when no encoding is available.
pub fn decode_text_simple(bytes: &[u8]) -> String {
    // Try UTF-16BE first (BOM marker)
    if bytes.len() >= 2 && bytes[0] == 0xFE && bytes[1] == 0xFF {
        let utf16: Vec<u16> = bytes[2..]
            .chunks(2)
            .filter_map(|c| {
                if c.len() == 2 {
                    Some(u16::from_be_bytes([c[0], c[1]]))
                } else {
                    None
                }
            })
            .collect();
        return String::from_utf16(&utf16).unwrap_or_default();
    }

    // Try UTF-8
    if let Ok(s) = String::from_utf8(bytes.to_vec()) {
        return s;
    }

    // Fallback: Latin-1
    bytes.iter().map(|&b| b as char).collect()
}

// ---------------------------------------------------------------------------
// ToUnicode CMap parser
// ---------------------------------------------------------------------------

/// Parsed ToUnicode CMap: maps character codes to Unicode strings.
#[derive(Debug, Clone)]
pub(crate) struct ToUnicodeMap {
    /// Bytes per character code (1 or 2). Determined from codespace range.
    pub(crate) code_width: usize,
    /// Character code → Unicode string mapping (BTreeMap for deterministic key order). The
    /// letters of a right-to-left ligature stand in visual order, as the glyphs around it do.
    pub(crate) mappings: BTreeMap<u32, String>,
}

impl ToUnicodeMap {
    /// Decode a byte sequence using this CMap.
    pub(crate) fn decode(&self, bytes: &[u8]) -> String {
        self.decode_mapped(bytes, &mut None)
    }

    pub(crate) fn decode_mapped(
        &self,
        bytes: &[u8],
        mapping: &mut Option<Vec<SourceText>>,
    ) -> String {
        if let Some(mapping) = mapping {
            mapping.clear();
        }
        let mut result = String::new();
        let mut i = 0;
        while i < bytes.len() {
            let (code, len) = if self.code_width == 2 && i + 1 < bytes.len() {
                (u32::from(bytes[i]) << 8 | u32::from(bytes[i + 1]), 2)
            } else {
                (u32::from(bytes[i]), 1)
            };
            append(
                &mut result,
                i..i + len,
                self.mappings.get(&code).map_or("", String::as_str),
                mapping,
            );
            i += len;
        }
        result
    }

    /// Decode a simple font's single-byte codes, using `fallback` (the font's
    /// `/Encoding`) for each code this CMap leaves unmapped.
    ///
    /// The fallback is per code, not per string: a ToUnicode CMap that maps one
    /// glyph to a "no mapping" sentinel would otherwise silently drop that glyph
    /// from a run whose other codes decode (`314` read back as `34`), while the
    /// encoding still names it (`/one.SP`).
    pub(crate) fn decode_with_fallback(&self, bytes: &[u8], fallback: &EncodingMap) -> String {
        self.decode_fallback_mapped(bytes, fallback, &mut None)
    }

    pub(crate) fn decode_fallback_mapped(
        &self,
        bytes: &[u8],
        fallback: &EncodingMap,
        mapping: &mut Option<Vec<SourceText>>,
    ) -> String {
        debug_assert_eq!(self.code_width, 1);
        if let Some(mapping) = mapping {
            mapping.clear();
        }
        let mut result = String::new();
        for (i, &b) in bytes.iter().enumerate() {
            let text = self
                .mappings
                .get(&u32::from(b))
                .or_else(|| fallback.get(&b));
            append(
                &mut result,
                i..i + 1,
                text.map_or("", String::as_str),
                mapping,
            );
        }
        result
    }
}

/// Gives a glyph that several languages of the Arabic script share the letter of the language the
/// font shows. The initial and medial forms of yeh (`ي`, `ی`) look the same, as do those of heh
/// (`ه`, `ھ`), so a font draws both with one glyph, and Chrome's PDFs name it by the lower code
/// point, the Farsi yeh and the heh doachashmee: a search for the word fails.
///
/// The other letters of the font say which language it shows. Arabic has teh marbuta, its own kaf
/// and the dotted yeh; Persian adds peh, tcheh, jeh, keheh and gaf, and a yeh of its own, and
/// writes the same heh as Arabic. A letter of any other language (Urdu, Uyghur, Sindhi, where heh
/// doachashmee is a letter), or none that tells, leaves the text as the file names it.
fn settle_shared_arabic_forms(mappings: &mut BTreeMap<u32, String>) {
    use unicode_normalization::UnicodeNormalization;

    let is_yeh = |c: char| matches!(c, '\u{FBFE}' | '\u{FBFF}');
    let is_heh = |c: char| matches!(c, '\u{06BE}' | '\u{FBAA}'..='\u{FBAD}');
    let (mut has_shared, mut has_arabic, mut has_persian) = (false, false, false);
    for c in mappings.values().flat_map(|text| text.chars()) {
        if is_yeh(c) || is_heh(c) {
            has_shared = true;
            continue;
        }
        for letter in std::iter::once(c).nfkc() {
            match letter {
                // Teh marbuta, kaf, and yeh with its dots.
                '\u{0629}' | '\u{0643}' | '\u{064A}' => has_arabic = true,
                // Peh, tcheh, jeh, keheh, gaf.
                '\u{067E}' | '\u{0686}' | '\u{0698}' | '\u{06A9}' | '\u{06AF}' => {
                    has_persian = true;
                }
                // Letters added for other languages. Farsi yeh is no sign of one: alone or at the
                // end of a word, it is drawn like the Arabic alef maksura.
                '\u{0671}'..='\u{06CB}' | '\u{06CD}'..='\u{06D5}' => return,
                _ => {}
            }
        }
    }
    if !has_shared || !(has_arabic || has_persian) {
        return;
    }
    let settled = |c: char| match c {
        _ if is_heh(c) => '\u{0647}',
        _ if is_yeh(c) && !has_persian => '\u{064A}',
        _ => c,
    };
    for text in mappings.values_mut() {
        if text.chars().any(|c| settled(c) != c) {
            *text = text.chars().map(settled).collect();
        }
    }
}

/// Parse a hex string like "0048" into a u32 value.
pub(crate) fn parse_hex(s: &str) -> Option<u32> {
    u32::from_str_radix(s, 16).ok()
}

/// Extract the digits of the next `<...>` token from the start of `s`, without the white space
/// a hex string may hold anywhere (ISO 32000-1 §7.3.4.3): macOS writes a glyph that stands for
/// several characters as `<0066 0069>`.
/// Returns `(hex_str, remaining_after_>)` or `None` if no `<` is found.
pub(crate) fn next_angle_token(s: &str) -> Option<(Cow<'_, str>, &str)> {
    let start = s.find('<')? + 1;
    let end = s[start..].find('>')? + start;
    let hex = s[start..end].trim();
    let hex = if hex.contains(char::is_whitespace) {
        Cow::Owned(hex.split_whitespace().collect())
    } else {
        Cow::Borrowed(hex)
    };
    Some((hex, &s[end + 1..]))
}

/// Filter out Unicode noncharacters and control sentinels that ToUnicode CMaps
/// commonly use to indicate "no mapping" (U+FFFF, U+FFFE, U+FFFD).
/// Also drops other noncharacters (U+FDD0..U+FDEF, U+xFFFE, U+xFFFF).
fn sanitize_unicode(s: String) -> Option<String> {
    let filtered: String = s
        .chars()
        .filter(|&c| {
            let cp = c as u32;
            if cp == 0xFFFD || cp == 0xFFFE || cp == 0xFFFF {
                return false;
            }
            if (0xFDD0..=0xFDEF).contains(&cp) {
                return false;
            }
            // Plane-specific noncharacters: U+xFFFE and U+xFFFF for any plane
            if cp >= 0x10000 && (cp & 0xFFFF) >= 0xFFFE {
                return false;
            }
            // Private Use Area — PDF producers (notably Hancom) sometimes map
            // bullet/custom glyphs to PUA codepoints via the embedded TrueType
            // cmap. These render as tofu in markdown; treat them as unmapped.
            // Supplementary PUA planes are also dropped.
            if (0xE000..=0xF8FF).contains(&cp)
                || (0xF0000..=0xFFFFD).contains(&cp)
                || (0x100000..=0x10FFFD).contains(&cp)
            {
                return false;
            }
            true
        })
        .collect();
    if filtered.is_empty() {
        None
    } else {
        Some(filtered)
    }
}

/// Decode a hex string into a Unicode string.
/// The hex represents UTF-16BE code units (e.g., "0048" → "H", "D800DC00" → surrogate pair).
/// Noncharacter sentinels (U+FFFF etc.) commonly used by PDF producers to indicate
/// "no Unicode mapping" are stripped; returns None if nothing usable remains.
fn hex_to_unicode(hex: &str) -> Option<String> {
    if !hex.len().is_multiple_of(4) && hex.len() == 2 {
        // Single-byte mapping: treat as direct code point
        let cp = u32::from_str_radix(hex, 16).ok()?;
        let s = char::from_u32(cp).map(|c| c.to_string())?;
        return sanitize_unicode(s);
    }

    sanitize_unicode(String::from_utf16(&utf16_units(hex)?).ok()?)
}

/// The UTF-16BE code units of a hex string, four digits each.
fn utf16_units(hex: &str) -> Option<Vec<u16>> {
    let (groups, _) = hex.as_bytes().as_chunks::<4>();
    groups
        .iter()
        .map(|digits| u16::from_str_radix(std::str::from_utf8(digits).ok()?, 16).ok())
        .collect()
}

/// What the code `offset` past the start of a `bfrange` maps to: its destination string `dst`
/// with the last code unit raised by as much (ISO 32000-1 §9.10.3).
fn range_destination(dst: &str, offset: u32) -> Option<String> {
    let units = utf16_units(dst)?;
    // One unit or less -- or a code point written out in eight digits, which is not UTF-16 but
    // whose first unit would be a control character.
    if units.len() < 2 || (units.len() == 2 && (1..=0x10).contains(&units[0])) {
        let code = parse_hex(dst)?.checked_add(offset)?;
        return sanitize_unicode(char::from_u32(code)?.to_string());
    }
    let mut units = units;
    let last = units.last_mut()?;
    *last = last.checked_add(u16::try_from(offset).ok()?)?;
    sanitize_unicode(String::from_utf16(&units).ok()?)
}

/// Parse a ToUnicode CMap stream into a `ToUnicodeMap`.
pub(crate) fn parse_to_unicode_cmap(data: &[u8]) -> Option<ToUnicodeMap> {
    let text = String::from_utf8_lossy(data);
    let mut mappings = BTreeMap::new();
    let mut code_width: usize = 2; // default for Identity-H

    // Parse codespace range to determine code width
    if let Some(cs_start) = text.find("begincodespacerange") {
        if let Some(cs_end) = text[cs_start..].find("endcodespacerange") {
            let cs_block = &text[cs_start..cs_start + cs_end];
            // Look for hex strings like <0000> or <00>
            if let Some((hex, _)) = next_angle_token(cs_block) {
                code_width = (hex.len() / 2).max(1); // 2 hex digits = 1 byte
            }
        }
    }

    // Parse beginbfchar sections.
    // CMap producers may place all entries on a single line (no newlines), so we
    // scan the whole block for consecutive <code> <unicode> token pairs rather
    // than relying on one-pair-per-line formatting.
    let mut search_pos = 0;
    while let Some(start) = text[search_pos..].find("beginbfchar") {
        let block_start = search_pos + start + "beginbfchar".len();
        if let Some(end) = text[block_start..].find("endbfchar") {
            let block = &text[block_start..block_start + end];
            let mut rest = block;
            while let Some((code_hex, r)) = next_angle_token(rest) {
                rest = r;
                if let Some((uni_hex, r2)) = next_angle_token(rest) {
                    rest = r2;
                    if let Some(code) = parse_hex(&code_hex) {
                        if let Some(unicode_str) = hex_to_unicode(&uni_hex) {
                            mappings.insert(code, unicode_str);
                        }
                    }
                } else {
                    break;
                }
            }
            search_pos = block_start + end;
        } else {
            break;
        }
    }

    // Parse beginbfrange sections.
    // Same single-line tolerance as above.  Each entry is one of:
    //   simple form: <lo> <hi> <dst_start>
    //   array form:  <lo> <hi> [<u1> <u2> ...]
    search_pos = 0;
    while let Some(start) = text[search_pos..].find("beginbfrange") {
        let block_start = search_pos + start + "beginbfrange".len();
        if let Some(end) = text[block_start..].find("endbfrange") {
            let block = &text[block_start..block_start + end];
            let mut rest = block;
            while let Some((lo_hex, r)) = next_angle_token(rest) {
                let lo = match parse_hex(&lo_hex) {
                    Some(v) => v,
                    None => {
                        rest = r;
                        continue;
                    }
                };
                rest = r;

                // Read hi
                let (hi_hex, r) = match next_angle_token(rest) {
                    Some(x) => x,
                    None => break,
                };
                let hi = match parse_hex(&hi_hex) {
                    Some(v) => v,
                    None => {
                        rest = r;
                        continue;
                    }
                };
                rest = r;

                // Third element: <dst_start> or [<u1> <u2> ...]
                let trimmed = rest.trim_start();
                if trimmed.starts_with('[') {
                    // Array form
                    let arr_end = match trimmed.find(']') {
                        Some(e) => e,
                        None => break,
                    };
                    let arr = &trimmed[1..arr_end];
                    let mut unicodes: Vec<Cow<str>> = Vec::new();
                    let mut scan = arr;
                    while let Some((h, r)) = next_angle_token(scan) {
                        unicodes.push(h);
                        scan = r;
                    }
                    for (i, code) in (lo..=hi).enumerate() {
                        if let Some(uni_hex) = unicodes.get(i) {
                            if let Some(unicode_str) = hex_to_unicode(uni_hex) {
                                mappings.insert(code, unicode_str);
                            }
                        }
                    }
                    rest = &trimmed[arr_end + 1..];
                } else {
                    // Simple form
                    let (dst_hex, r) = match next_angle_token(trimmed) {
                        Some(x) => x,
                        None => break,
                    };
                    rest = r;
                    // Each of the last unit's values once: past them nothing more maps.
                    for (code, offset) in (lo..=hi).zip(0..=u32::from(u16::MAX)) {
                        if let Some(s) = range_destination(&dst_hex, offset) {
                            mappings.insert(code, s);
                        }
                    }
                }
            }
            search_pos = block_start + end;
        } else {
            break;
        }
    }

    if mappings.is_empty() {
        return None;
    }

    // A glyph that stands for several right-to-left letters (lam-alef, a letter and its points)
    // names them in reading order. The glyphs of a line stand in visual order, and the line is
    // reversed as a whole, letter by letter.
    for text in mappings.values_mut() {
        if text.chars().nth(1).is_some() && contains_rtl(text) {
            *text = text.chars().rev().collect();
        }
    }

    // Auto-correct code_width based on actual mapping keys.
    // Some CMaps declare a 2-byte codespace (e.g., <0000> <FFFF>) but
    // actually only use single-byte codes (max key <= 0xFF). This is common
    // for Type1 fonts with custom encodings.
    if code_width == 2 {
        let max_key = mappings.keys().copied().max().unwrap_or(0);
        if max_key <= 0xFF {
            code_width = 1;
        }
    }

    settle_shared_arabic_forms(&mut mappings);
    Some(ToUnicodeMap {
        code_width,
        mappings,
    })
}

// ---------------------------------------------------------------------------
// TrueType cmap table parser
// ---------------------------------------------------------------------------

/// Parse a TrueType font's cmap table to build a GID→Unicode mapping.
///
/// For Identity-H CID fonts, the character codes in the content stream are 2-byte
/// glyph IDs (GIDs). The TrueType cmap table maps Unicode code points → GIDs.
/// We reverse this to get GID → Unicode.
///
/// With `adobe_symbol` set (the font is the Adobe Symbol font) and no Unicode subtable, the
/// Windows symbol subtable (platform 3, encoding 0) is read too: its codes stand at
/// `0xF000 + code` of the font's built-in encoding (ISO 32000-1 §9.6.6.4 for TrueType symbolic
/// fonts; the OpenType `cmap` notes), which for Symbol is the Adobe Symbol encoding. Another
/// symbolic font's codes mean something else, so the subtable is read only for a font that
/// says it is Symbol.
pub(crate) fn parse_truetype_cmap_table(data: &[u8], adobe_symbol: bool) -> Option<ToUnicodeMap> {
    if data.len() < 12 {
        return None;
    }

    // Read TrueType offset table
    let num_tables = u16::from_be_bytes([data[4], data[5]]) as usize;

    // Find the 'cmap' table
    let mut cmap_offset = 0u32;
    let mut cmap_length = 0u32;
    for i in 0..num_tables {
        let record_offset = 12 + i * 16;
        if record_offset + 16 > data.len() {
            break;
        }
        let tag = &data[record_offset..record_offset + 4];
        if tag == b"cmap" {
            cmap_offset = u32::from_be_bytes([
                data[record_offset + 8],
                data[record_offset + 9],
                data[record_offset + 10],
                data[record_offset + 11],
            ]);
            cmap_length = u32::from_be_bytes([
                data[record_offset + 12],
                data[record_offset + 13],
                data[record_offset + 14],
                data[record_offset + 15],
            ]);
            break;
        }
    }

    if cmap_offset == 0 {
        return None;
    }

    let cmap = data.get(cmap_offset as usize..)?;
    let cmap_len = cmap_length as usize;
    if cmap.len() < 4 || cmap_len < 4 {
        return None;
    }

    // cmap header: version (u16), numTables (u16)
    let num_subtables = u16::from_be_bytes([cmap[2], cmap[3]]) as usize;

    // Find the best subtable. (3,10)/(0,4) carry the full Unicode repertoire
    // (BMP + supplementary planes, format 12) and are preferred over a sibling
    // (3,1)/(0,3) BMP-only subtable (format 4) per the OpenType spec's own guidance —
    // a font missing supplementary-plane coverage would otherwise silently lose any
    // character above U+FFFF even when a format-12 subtable is right there.
    let mut best_offset: Option<u32> = None;
    let mut best_priority = 0u8;
    let mut best_is_symbol_subtable = false;

    for i in 0..num_subtables {
        let rec = 4 + i * 8;
        if rec + 8 > cmap_len {
            break;
        }
        let Some(record) = cmap.get(rec..rec + 8) else {
            break;
        };
        let platform_id = u16::from_be_bytes([record[0], record[1]]);
        let encoding_id = u16::from_be_bytes([record[2], record[3]]);
        let offset = u32::from_be_bytes([record[4], record[5], record[6], record[7]]);

        let priority = match (platform_id, encoding_id) {
            (3, 10) => 4, // Windows Unicode full repertoire (BMP + supplementary) — best
            (3, 1) => 3,  // Windows Unicode BMP
            (0, 4) => 2,  // Unicode full repertoire
            (0, 3) => 2,  // Unicode BMP
            (0, _) => 1,  // Any Unicode
            (3, 0) if adobe_symbol => 1, // Windows symbol: the font's own codes, last resort
            _ => 0,
        };

        if priority > best_priority {
            best_priority = priority;
            best_offset = Some(offset);
            best_is_symbol_subtable = (platform_id, encoding_id) == (3, 0);
        }
    }

    let subtable_offset = best_offset? as usize;
    if subtable_offset.saturating_add(2) > cmap_len {
        return None;
    }

    let subtable = cmap.get(subtable_offset..)?;
    let format = u16::from_be_bytes(*subtable.first_chunk()?);

    // Build Unicode→GID map, then reverse to GID→Unicode
    let unicode_to_gid = match format {
        4 => parse_cmap_format4(subtable)?,
        12 => parse_cmap_format12(subtable)?,
        _ => {
            log::debug!("Unsupported cmap subtable format {}", format);
            return None;
        }
    };

    // A symbol subtable's codes are the Symbol font's own: `0xF000 + code` (or `code`) is a place
    // in the Adobe Symbol encoding, whose characters the table below names.
    let unicode_to_gid: HashMap<u32, u16> = if best_is_symbol_subtable {
        unicode_to_gid
            .into_iter()
            .filter_map(|(cp, gid)| {
                let code = match cp {
                    0xF000..=0xF0FF => cp - 0xF000,
                    0..=0xFF => cp,
                    _ => return None,
                };
                let mapped = super::core14_data::SYMBOL_UNICODE[code as usize];
                (mapped != 0).then_some((mapped, gid))
            })
            .collect()
    } else {
        unicode_to_gid
    };

    // Reverse: GID → Unicode using BTreeMap so iteration over unicode_to_gid
    // proceeds in code-point order — guarantees we keep the lowest Unicode
    // code point for each GID, matching the comment's intent deterministically.
    let mut gid_to_unicode: BTreeMap<u32, String> = BTreeMap::new();
    let mut sorted_unicode_gid: Vec<(u32, u16)> = unicode_to_gid.into_iter().collect();
    sorted_unicode_gid.sort_unstable_by_key(|(cp, _)| *cp);
    for (unicode_cp, gid) in &sorted_unicode_gid {
        if *gid > 0 {
            // Only keep the first mapping for each GID (lowest Unicode code point)
            if let Some(s) = char::from_u32(*unicode_cp)
                .map(|c| c.to_string())
                .and_then(sanitize_unicode)
            {
                gid_to_unicode.entry(*gid as u32).or_insert(s);
            }
        }
    }

    if gid_to_unicode.is_empty() {
        return None;
    }

    log::debug!(
        "Parsed embedded TrueType cmap: {} GID→Unicode mappings",
        gid_to_unicode.len()
    );

    Some(ToUnicodeMap {
        code_width: 2, // Identity-H always uses 2-byte codes
        mappings: gid_to_unicode,
    })
}

/// Parse cmap format 4 (Segment mapping to delta values).
/// Returns a map of Unicode code point → glyph ID.
fn parse_cmap_format4(data: &[u8]) -> Option<HashMap<u32, u16>> {
    if data.len() < 14 {
        return None;
    }

    let seg_count_x2 = u16::from_be_bytes([data[6], data[7]]) as usize;
    let seg_count = seg_count_x2 / 2;

    // Offsets into the subtable
    let end_codes_offset = 14;
    let start_codes_offset = end_codes_offset + seg_count_x2 + 2; // +2 for reservedPad
    let id_delta_offset = start_codes_offset + seg_count_x2;
    let id_range_offset_offset = id_delta_offset + seg_count_x2;

    let needed = id_range_offset_offset + seg_count_x2;
    if needed > data.len() {
        return None;
    }

    let mut result = HashMap::new();

    for seg in 0..seg_count {
        let end_code = u16::from_be_bytes([
            data[end_codes_offset + seg * 2],
            data[end_codes_offset + seg * 2 + 1],
        ]);
        let start_code = u16::from_be_bytes([
            data[start_codes_offset + seg * 2],
            data[start_codes_offset + seg * 2 + 1],
        ]);
        let id_delta = i16::from_be_bytes([
            data[id_delta_offset + seg * 2],
            data[id_delta_offset + seg * 2 + 1],
        ]);
        let id_range_offset = u16::from_be_bytes([
            data[id_range_offset_offset + seg * 2],
            data[id_range_offset_offset + seg * 2 + 1],
        ]);

        if start_code == 0xFFFF {
            break;
        }

        for code in start_code..=end_code {
            let gid = if id_range_offset == 0 {
                (code as i32 + id_delta as i32) as u16
            } else {
                // glyphId = *(idRangeOffset[i]/2 + (c - startCode[i]) + &idRangeOffset[i])
                let glyph_idx_offset = id_range_offset_offset
                    + seg * 2
                    + id_range_offset as usize
                    + (code - start_code) as usize * 2;
                if glyph_idx_offset + 1 < data.len() {
                    let gid_raw =
                        u16::from_be_bytes([data[glyph_idx_offset], data[glyph_idx_offset + 1]]);
                    if gid_raw != 0 {
                        (gid_raw as i32 + id_delta as i32) as u16
                    } else {
                        0
                    }
                } else {
                    0
                }
            };

            if gid != 0 {
                result.insert(code as u32, gid);
            }
        }
    }

    Some(result)
}

/// Parse cmap format 12 (Segmented coverage, 32-bit).
/// Returns a map of Unicode code point → glyph ID.
fn parse_cmap_format12(data: &[u8]) -> Option<HashMap<u32, u16>> {
    if data.len() < 16 {
        return None;
    }

    let n_groups = u32::from_be_bytes([data[12], data[13], data[14], data[15]]) as usize;
    let mut result = HashMap::new();

    for i in 0..n_groups {
        let offset = 16 + i * 12;
        if offset + 12 > data.len() {
            break;
        }
        let start_char = u32::from_be_bytes([
            data[offset],
            data[offset + 1],
            data[offset + 2],
            data[offset + 3],
        ]);
        let end_char = u32::from_be_bytes([
            data[offset + 4],
            data[offset + 5],
            data[offset + 6],
            data[offset + 7],
        ]);
        let start_gid = u32::from_be_bytes([
            data[offset + 8],
            data[offset + 9],
            data[offset + 10],
            data[offset + 11],
        ]);

        // Reject an inverted range (end < start — malformed/adversarial input)
        // before the subtraction below, which would otherwise underflow. Also
        // limits range size to prevent excessive memory usage.
        if end_char < start_char || end_char - start_char > 0x10000 {
            continue;
        }

        for code in start_char..=end_char {
            let Some(gid) = start_gid.checked_add(code - start_char) else {
                break;
            };
            if gid != 0 && gid <= 0xFFFF {
                result.insert(code, gid as u16);
            }
        }
    }

    Some(result)
}

/// Check if a decoded string is likely binary garbage (CID bytes interpreted as Latin-1).
///
/// Heuristic: if a significant proportion of characters are in the Latin-1 supplement
/// range (0x80–0xFF) and not common accented characters, it's probably garbage.
pub(crate) fn is_likely_binary(text: &str) -> bool {
    if text.is_empty() {
        return false;
    }

    let total_chars = text.chars().count();
    if total_chars == 0 {
        return false;
    }

    let suspicious_count = text
        .chars()
        .filter(|&c| {
            let code = c as u32;
            // Control characters (except common whitespace)
            (code < 0x20 && !matches!(c, '\n' | '\r' | '\t'))
        // High Latin-1 supplement characters that rarely appear in real text
        || (0x80..0xA0).contains(&code)
        // Private Use Area
        || (0xE000..=0xF8FF).contains(&code)
        })
        .count();

    // If more than 30% of characters are suspicious, it's likely garbage
    suspicious_count as f32 / total_chars as f32 > 0.3
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_decode_text_simple_utf8() {
        assert_eq!(decode_text_simple(b"Hello"), "Hello");
    }

    #[test]
    fn test_decode_text_simple_latin1() {
        // 0xE9 = 'é' in Latin-1
        let bytes = vec![0x48, 0x65, 0x6C, 0x6C, 0xE9];
        let text = decode_text_simple(&bytes);
        assert_eq!(text, "Hellé");
    }

    #[test]
    fn test_decode_text_simple_utf16be() {
        // UTF-16BE BOM + "Hi"
        let bytes = vec![0xFE, 0xFF, 0x00, 0x48, 0x00, 0x69];
        assert_eq!(decode_text_simple(&bytes), "Hi");
    }

    #[test]
    fn test_parse_to_unicode_cmap_bfchar() {
        let cmap = b"/CIDInit /ProcSet findresource begin
12 dict begin
begincmap
1 begincodespacerange
<0000> <ffff>
endcodespacerange
3 beginbfchar
<0003> <0020>
<001C> <0039>
<0024> <0041>
endbfchar
endcmap";
        let map = parse_to_unicode_cmap(cmap).unwrap();
        // code_width auto-corrected to 1 because max key (0x24=36) <= 0xFF
        assert_eq!(map.code_width, 1);
        assert_eq!(map.mappings.get(&0x0003), Some(&" ".to_string()));
        assert_eq!(map.mappings.get(&0x001C), Some(&"9".to_string()));
        assert_eq!(map.mappings.get(&0x0024), Some(&"A".to_string()));
    }

    #[test]
    fn test_parse_to_unicode_cmap_bfchar_2byte() {
        // CMap with codes > 0xFF should keep code_width=2
        let cmap = b"1 begincodespacerange
<0000> <ffff>
endcodespacerange
2 beginbfchar
<0100> <AC00>
<0200> <AD00>
endbfchar";
        let map = parse_to_unicode_cmap(cmap).unwrap();
        assert_eq!(map.code_width, 2);
        assert_eq!(map.mappings.get(&0x0100), Some(&"\u{AC00}".to_string()));
    }

    #[test]
    fn test_parse_to_unicode_cmap_bfrange() {
        let cmap = b"1 begincodespacerange
<00> <FF>
endcodespacerange
1 beginbfrange
<20> <7E> <0020>
endbfrange";
        let map = parse_to_unicode_cmap(cmap).unwrap();
        assert_eq!(map.code_width, 1);
        assert_eq!(map.mappings.get(&0x20), Some(&" ".to_string()));
        assert_eq!(map.mappings.get(&0x41), Some(&"A".to_string()));
        assert_eq!(map.mappings.get(&0x7E), Some(&"~".to_string()));
    }

    #[test]
    fn test_to_unicode_map_decode_1byte() {
        // CMap with small keys: auto-corrected to code_width=1
        let cmap = b"1 begincodespacerange
<0000> <ffff>
endcodespacerange
3 beginbfchar
<0003> <0020>
<001C> <0039>
<0024> <0041>
endbfchar";
        let map = parse_to_unicode_cmap(cmap).unwrap();
        assert_eq!(map.code_width, 1);
        // Decode single-byte codes: 0x03=space, 0x1C='9', 0x24='A'
        let result = map.decode(&[0x03, 0x1C, 0x24]);
        assert_eq!(result, " 9A");
    }

    #[test]
    fn test_to_unicode_map_decode_2byte() {
        // CMap with large keys: stays code_width=2
        let cmap = b"1 begincodespacerange
<0000> <ffff>
endcodespacerange
2 beginbfchar
<0100> <AC00>
<0101> <AC01>
endbfchar";
        let map = parse_to_unicode_cmap(cmap).unwrap();
        assert_eq!(map.code_width, 2);
        // Decode 2-byte codes
        let result = map.decode(&[0x01, 0x00, 0x01, 0x01]);
        assert_eq!(result, "\u{AC00}\u{AC01}");
    }

    #[test]
    fn white_space_inside_a_hex_string_is_no_part_of_it() {
        let cmap = b"1 begincodespacerange <0 0> <F F> endcodespacerange
            2 beginbfchar <28> <0e1b 0e47> <29> <0066\n0069> endbfchar
            1 beginbfrange <30> <31> [<0066 006C> <0041>] endbfrange";
        let map = parse_to_unicode_cmap(cmap).unwrap();
        assert_eq!(map.code_width, 1);
        assert_eq!(map.decode(b"\x28\x29\x30\x31"), "\u{0e1b}\u{0e47}fiflA");
    }

    #[test]
    fn a_range_starting_at_several_characters_or_a_surrogate_pair_raises_the_last() {
        let cmap = b"1 begincodespacerange <00> <FF> endcodespacerange
            3 beginbfrange <10> <11> <00660069> <20> <21> <D83DDE00> <30> <30> <0001F600> endbfrange";
        let map = parse_to_unicode_cmap(cmap).unwrap();
        assert_eq!(
            map.decode(b"\x10\x11\x20\x21\x30"),
            "fifj\u{1F600}\u{1F601}\u{1F600}"
        );
    }

    #[test]
    fn test_parse_to_unicode_cmap_single_line_bfchar() {
        // All entries on a single line — the format produced by some Korean PDF generators.
        // Previously only the first pair was extracted; now all 100 must be registered.
        let cmap = b"1 begincodespacerange <0000> <FFFF> endcodespacerange 100 beginbfchar <0047> <0020> <004C> <0025> <004F> <0028> <0050> <0029> <0051> <002A> <0053> <002C> <0054> <002D> <0055> <002E> <0056> <002F> <0057> <0030> <0058> <0031> <0059> <0032> <005A> <0033> <005B> <0034> <005C> <0035> <005D> <0036> <005E> <0037> <005F> <0038> <0060> <0039> <0061> <003A> <0068> <0041> <006C> <0045> <006D> <0046> <0070> <0049> <0073> <004C> <0075> <004E> <0078> <0051> <007B> <0054> <007D> <0056> <0088> <0061> <008C> <0065> <008E> <0067> <0092> <006B> <0093> <006C> <0094> <006D> <009F> <0078> <00A2> <007B> <00A4> <007D> <00A5> <007E> <0E49> <2161> <1D34> <AC00> <1D38> <AC04> <1D3C> <AC08> <1D44> <AC10> <1D49> <AC15> <1D50> <AC1C> <1DA4> <AC70> <1DA8> <AC74> <1DB4> <AC80> <1DC0> <AC8C> <1DF1> <ACBD> <1DF8> <ACC4> <1E14> <ACE0> <1E18> <ACE4> <1E29> <ACF5> <1E30> <ACFC> <1E84> <AD50> <1EA0> <AD6C> <1EA1> <AD6D> <1F2C> <ADF8> <1F30> <ADFC> <1F3C> <AE08> <1F3D> <AE09> <1F64> <AE30> <1F6C> <AE38> <1F74> <AE40> <1F80> <AE4C> <1F81> <AE4D> <1F84> <AE50> <1F9C> <AE68> <1FAF> <AE7B> <20F4> <AFC0> endbfchar endcmap";
        let map = parse_to_unicode_cmap(cmap).unwrap();
        assert_eq!(map.code_width, 2);
        assert_eq!(map.mappings.len(), 72, "all 72 pairs must be registered");
        assert_eq!(map.mappings.get(&0x0047), Some(&" ".to_string())); // first pair
        assert_eq!(map.mappings.get(&0x1D34), Some(&"\u{AC00}".to_string())); // 가
        assert_eq!(map.mappings.get(&0x1F3C), Some(&"\u{AE08}".to_string())); // 게
        assert_eq!(map.mappings.get(&0x20F4), Some(&"\u{AFC0}".to_string())); // last pair
    }

    #[test]
    fn test_parse_to_unicode_cmap_single_line_bfrange() {
        // Multiple ranges on a single line (no newlines).
        let cmap = b"1 begincodespacerange <0000> <FFFF> endcodespacerange 2 beginbfrange <0020> <0021> <0041> <0030> <0039> <0030> endbfrange endcmap";
        let map = parse_to_unicode_cmap(cmap).unwrap();
        // Range 1: <0020>-<0021> starting at U+0041 → A, B
        assert_eq!(map.mappings.get(&0x0020), Some(&"A".to_string()));
        assert_eq!(map.mappings.get(&0x0021), Some(&"B".to_string()));
        // Range 2: <0030>-<0039> starting at U+0030 → 0..9
        assert_eq!(map.mappings.get(&0x0030), Some(&"0".to_string()));
        assert_eq!(map.mappings.get(&0x0039), Some(&"9".to_string()));
    }

    #[test]
    fn test_parse_to_unicode_cmap_bfrange_past_u32_max_maps_nothing() {
        let cmap = b"1 beginbfchar <02> <0041> endbfchar
1 beginbfrange <00> <01> <FFFFFFFF> endbfrange";
        let map = parse_to_unicode_cmap(cmap).unwrap();
        assert_eq!(map.mappings, BTreeMap::from([(2, "A".to_string())]));
    }

    // ---------------------------------------------------------------------------
    // Hancom PUA / noncharacter sentinel stripping (a3c834e regression coverage)
    // ---------------------------------------------------------------------------
    //
    // `sanitize_unicode` fixed a real defect observed against a 27-page Hancom PDF
    // (U+FFFF/PUA tofu 1000 -> 0), but shipped with no dedicated test — a refactor of
    // `hex_to_unicode` or the TrueType cmap reversal could silently reintroduce it.
    // These tests lock in both call sites the original fix touched.

    #[test]
    fn test_sanitize_unicode_strips_uffff_sentinel() {
        assert_eq!(sanitize_unicode("\u{FFFF}".to_string()), None);
    }

    #[test]
    fn test_sanitize_unicode_strips_pua_codepoint() {
        // Hancom maps bullet/custom glyphs into the PUA (U+E000..U+F8FF).
        assert_eq!(sanitize_unicode("\u{E000}".to_string()), None);
        assert_eq!(sanitize_unicode("\u{F8FF}".to_string()), None);
    }

    #[test]
    fn test_sanitize_unicode_keeps_ordinary_text() {
        assert_eq!(sanitize_unicode("A".to_string()), Some("A".to_string()));
    }

    #[test]
    fn test_sanitize_unicode_drops_sentinel_chars_from_mixed_string_without_emptying_it() {
        // A string with both a real character and an embedded sentinel keeps the real
        // one — `filter` drops chars individually, it does not reject the whole string.
        let mixed = format!("A{}B", '\u{FFFF}');
        assert_eq!(sanitize_unicode(mixed), Some("AB".to_string()));
    }

    #[test]
    fn test_parse_to_unicode_cmap_bfchar_drops_uffff_sentinel() {
        // Hancom ToUnicode CMaps use <FFFF> as an explicit "no mapping" marker.
        // char::from_u32(0xFFFF) is a valid Rust char, so without sanitize_unicode
        // this sentinel leaks into the decoded text as literal U+FFFF tofu.
        let cmap = b"1 begincodespacerange
<0000> <FFFF>
endcodespacerange
2 beginbfchar
<0001> <FFFF>
<0002> <0041>
endbfchar";
        let map = parse_to_unicode_cmap(cmap).unwrap();
        assert_eq!(
            map.mappings.get(&0x0001),
            None,
            "sentinel must not be registered"
        );
        assert_eq!(map.mappings.get(&0x0002), Some(&"A".to_string()));
    }

    #[test]
    fn test_parse_to_unicode_cmap_bfchar_drops_pua_codepoint() {
        // Hancom maps bullet/custom glyphs to PUA codepoints via ToUnicode too, not
        // only via the embedded TrueType cmap.
        let cmap = b"1 begincodespacerange
<0000> <FFFF>
endcodespacerange
2 beginbfchar
<0001> <E000>
<0002> <0041>
endbfchar";
        let map = parse_to_unicode_cmap(cmap).unwrap();
        assert_eq!(
            map.mappings.get(&0x0001),
            None,
            "PUA mapping must not be registered"
        );
        assert_eq!(map.mappings.get(&0x0002), Some(&"A".to_string()));
    }

    #[test]
    fn test_parse_to_unicode_cmap_bfrange_drops_pua_codepoints_mid_range() {
        // A dst_start range landing entirely in the PUA must drop every code in it
        // (bfrange expands one char::from_u32 at a time) without affecting an
        // unrelated bfchar entry — proves the drop is per-code, not "whole map empty".
        let cmap = b"1 begincodespacerange
<0000> <FFFF>
endcodespacerange
1 beginbfchar
<0000> <0041>
endbfchar
1 beginbfrange
<0001> <0003> <E000>
endbfrange";
        let map = parse_to_unicode_cmap(cmap).unwrap();
        assert_eq!(map.mappings.get(&0x0000), Some(&"A".to_string()));
        assert_eq!(map.mappings.get(&0x0001), None);
        assert_eq!(map.mappings.get(&0x0002), None);
        assert_eq!(map.mappings.get(&0x0003), None);
    }

    #[test]
    fn test_to_unicode_map_decode_silently_skips_sentinel_codes() {
        let cmap = b"1 begincodespacerange
<0000> <FFFF>
endcodespacerange
3 beginbfchar
<0001> <0041>
<0002> <FFFF>
<0003> <0042>
endbfchar";
        let map = parse_to_unicode_cmap(cmap).unwrap();
        let result = map.decode(&[0x00, 0x01, 0x00, 0x02, 0x00, 0x03]);
        assert_eq!(
            result, "AB",
            "the unmapped sentinel code must be skipped, not tofu'd"
        );
    }

    /// A code the CMap leaves unmapped (here: mapped to the U+FFFD sentinel) is
    /// decoded through the encoding, while mapped codes keep the CMap's answer.
    #[test]
    fn test_to_unicode_map_decode_with_fallback_fills_unmapped_codes() {
        let cmap = b"1 begincodespacerange
<00> <FF>
endcodespacerange
3 beginbfchar
<0D> <0033>
<13> <FFFD>
<0A> <0034>
endbfchar";
        let map = parse_to_unicode_cmap(cmap).unwrap();
        let encoding: EncodingMap = [(0x13, "1".into()), (0x0D, "x".into())]
            .into_iter()
            .collect();
        assert_eq!(map.decode(&[0x0D, 0x13, 0x0A]), "34");
        assert_eq!(
            map.decode_with_fallback(&[0x0D, 0x13, 0x0A], &encoding),
            "314"
        );
    }

    #[test]
    fn test_parse_to_unicode_cmap_bfchar_non_utf8_destination_maps_nothing() {
        let cmap = b"2 beginbfchar <01> <000\xFF> <02> <0041> endbfchar";
        let map = parse_to_unicode_cmap(cmap).unwrap();
        assert_eq!(map.mappings, BTreeMap::from([(2, "A".to_string())]));
    }

    /// Builds a format-4 `cmap` subtable body (what `parse_cmap_format4` receives,
    /// starting at its own `format` field). Four segments: 'A'..'C' -> GID 5..7 and
    /// 'D' -> GID 10 via idDelta, the PUA codepoint U+E000 -> GID 9 via idRangeOffset
    /// (the shape a real embedded Hancom subset font uses for its custom glyphs), and
    /// the mandatory 0xFFFF terminator segment.
    fn format4_subtable_ascii_and_pua() -> Vec<u8> {
        let seg_count: u16 = 4; // 'A'..'C', 'D', U+E000, terminator
        let seg_count_x2 = seg_count * 2;
        let mut subtable = Vec::new();
        subtable.extend_from_slice(&4u16.to_be_bytes()); // format
        subtable.extend_from_slice(&0u16.to_be_bytes()); // length (unused by parser)
        subtable.extend_from_slice(&0u16.to_be_bytes()); // language
        subtable.extend_from_slice(&seg_count_x2.to_be_bytes());
        subtable.extend_from_slice(&0u16.to_be_bytes()); // searchRange (unused)
        subtable.extend_from_slice(&0u16.to_be_bytes()); // entrySelector (unused)
        subtable.extend_from_slice(&0u16.to_be_bytes()); // rangeShift (unused)
                                                         // endCode[4]
        for end in [0x0043u16, 0x0044, 0xE000, 0xFFFF] {
            subtable.extend_from_slice(&end.to_be_bytes());
        }
        subtable.extend_from_slice(&0u16.to_be_bytes()); // reservedPad
                                                         // startCode[4]
        for start in [0x0041u16, 0x0044, 0xE000, 0xFFFF] {
            subtable.extend_from_slice(&start.to_be_bytes());
        }
        // idDelta[4]: seg0 maps 'A'/'B'/'C' -> GID 5/6/7 (5 - 0x41 = -60); seg1 maps
        // 'D' -> GID 10 (10 - 0x44 = -58); seg2 (PUA) uses idRangeOffset instead, so
        // its own delta is 0; terminator unused.
        for delta in [-60i16, -58, 0, 1] {
            subtable.extend_from_slice(&delta.to_be_bytes());
        }
        // idRangeOffset[4]: seg2 (index 2) points past its own slot to a 1-entry
        // glyphIdArray appended right after this array — distance = seg_count_x2 -
        // (2 * seg_index) = 8 - 4 = 4.
        for range_offset in [0u16, 0, 4, 0] {
            subtable.extend_from_slice(&range_offset.to_be_bytes());
        }
        subtable.extend_from_slice(&9u16.to_be_bytes()); // glyphIdArray[0] = GID 9
        subtable
    }

    /// Builds a format-12 `cmap` subtable body: one group maps ASCII 'A'..'C' to GIDs
    /// 5..7 (mirroring the format-4 fixture), a second maps the *supplementary-plane*
    /// PUA codepoint U+F0000 — a range format-4 cannot even represent, since its
    /// 16-bit segments are BMP-only — to GID 9. Deliberately does not mention GID 10
    /// (format-4's 'D'), so a test can tell the two subtables apart by whether GID 10
    /// resolves at all.
    fn format12_subtable_ascii_and_supplementary_pua() -> Vec<u8> {
        let mut subtable = Vec::new();
        subtable.extend_from_slice(&12u16.to_be_bytes()); // format
        subtable.extend_from_slice(&0u16.to_be_bytes()); // reserved
        subtable.extend_from_slice(&0u32.to_be_bytes()); // length (unused by parser)
        subtable.extend_from_slice(&0u32.to_be_bytes()); // language (unused)
        subtable.extend_from_slice(&2u32.to_be_bytes()); // nGroups
                                                         // group 0: 'A'..'C' -> GID 5..7
        subtable.extend_from_slice(&0x0041u32.to_be_bytes());
        subtable.extend_from_slice(&0x0043u32.to_be_bytes());
        subtable.extend_from_slice(&5u32.to_be_bytes());
        // group 1: U+F0000 (supplementary-plane PUA) -> GID 9
        subtable.extend_from_slice(&0xF0000u32.to_be_bytes());
        subtable.extend_from_slice(&0xF0000u32.to_be_bytes());
        subtable.extend_from_slice(&9u32.to_be_bytes());
        subtable
    }

    /// Wraps one or more `(platformID, encodingID, subtable bytes)` `cmap` records in
    /// a minimal single-table sfnt font: an sfnt header (12 bytes) + one
    /// table-directory record for `cmap` (16 bytes) + the `cmap` table itself (a
    /// version/numTables header, one subtable record per entry, then the subtable
    /// bodies back to back) — exactly what `parse_truetype_cmap_table` reads.
    fn wrap_cmap_subtables(records: &[(u16, u16, Vec<u8>)]) -> Vec<u8> {
        let header_len = 4 + records.len() * 8;
        let mut cmap_table = Vec::new();
        cmap_table.extend_from_slice(&0u16.to_be_bytes()); // version
        cmap_table.extend_from_slice(&(records.len() as u16).to_be_bytes()); // numTables
        let mut body = Vec::new();
        let mut offset = header_len as u32;
        for (platform_id, encoding_id, subtable) in records {
            cmap_table.extend_from_slice(&platform_id.to_be_bytes());
            cmap_table.extend_from_slice(&encoding_id.to_be_bytes());
            cmap_table.extend_from_slice(&offset.to_be_bytes());
            offset += subtable.len() as u32;
            body.extend_from_slice(subtable);
        }
        cmap_table.extend_from_slice(&body);

        // -- sfnt wrapper: header + one 'cmap' table-directory record --
        let cmap_offset: u32 = 12 + 16; // sfnt header + one directory record
        let mut font = Vec::new();
        font.extend_from_slice(&0x0001_0000u32.to_be_bytes()); // sfnt version
        font.extend_from_slice(&1u16.to_be_bytes()); // numTables
        font.extend_from_slice(&0u16.to_be_bytes()); // searchRange (unused)
        font.extend_from_slice(&0u16.to_be_bytes()); // entrySelector (unused)
        font.extend_from_slice(&0u16.to_be_bytes()); // rangeShift (unused)
        font.extend_from_slice(b"cmap");
        font.extend_from_slice(&0u32.to_be_bytes()); // checksum (unused)
        font.extend_from_slice(&cmap_offset.to_be_bytes());
        font.extend_from_slice(&(cmap_table.len() as u32).to_be_bytes());
        font.extend_from_slice(&cmap_table);
        font
    }

    fn minimal_truetype_font_with_format4_cmap() -> Vec<u8> {
        wrap_cmap_subtables(&[(3, 1, format4_subtable_ascii_and_pua())])
    }

    #[test]
    fn test_parse_truetype_cmap_table_reverses_format4_segments() {
        let font = minimal_truetype_font_with_format4_cmap();
        let map = parse_truetype_cmap_table(&font, false).expect("must parse the synthetic font");
        assert_eq!(map.mappings.get(&5), Some(&"A".to_string()));
        assert_eq!(map.mappings.get(&6), Some(&"B".to_string()));
        assert_eq!(map.mappings.get(&7), Some(&"C".to_string()));
    }

    #[test]
    fn test_parse_truetype_cmap_table_drops_pua_gid() {
        // Hancom subset fonts map custom/bullet glyphs to PUA codepoints in their own
        // embedded cmap. GID 9 exists in the font (mapped from U+E000) but must not
        // surface in the reversed table — the PUA source codepoint is filtered by
        // sanitize_unicode before the GID->Unicode entry is ever inserted.
        let font = minimal_truetype_font_with_format4_cmap();
        let map = parse_truetype_cmap_table(&font, false).expect("must parse the synthetic font");
        assert_eq!(
            map.mappings.get(&9),
            None,
            "PUA-sourced GID must be dropped, not surfaced as tofu"
        );
    }

    /// A format-4 body of the Windows symbol subtable the way a Word-made Symbol font writes it:
    /// each code of the font's own encoding at `0xF000 + code` — `+` (0x2B), `=` (0x3D),
    /// `≤` (0xA3) — to GIDs 3, 4, 5.
    fn format4_symbol_subtable() -> Vec<u8> {
        let codes = [0xF02Bu16, 0xF03D, 0xF0A3, 0xFFFF];
        let gids = [3u16, 4, 5, 0];
        let mut subtable = Vec::new();
        subtable.extend_from_slice(&4u16.to_be_bytes());
        subtable.extend_from_slice(&0u16.to_be_bytes());
        subtable.extend_from_slice(&0u16.to_be_bytes());
        subtable.extend_from_slice(&8u16.to_be_bytes()); // segCountX2
        subtable.extend_from_slice(&[0; 6]); // searchRange, entrySelector, rangeShift
        for end in codes {
            subtable.extend_from_slice(&end.to_be_bytes());
        }
        subtable.extend_from_slice(&0u16.to_be_bytes()); // reservedPad
        for start in codes {
            subtable.extend_from_slice(&start.to_be_bytes());
        }
        for (code, gid) in codes.iter().zip(gids) {
            let delta = (i32::from(gid) - i32::from(*code)) as i16;
            subtable.extend_from_slice(&delta.to_be_bytes());
        }
        subtable.extend_from_slice(&[0; 8]); // idRangeOffset
        subtable
    }

    #[test]
    fn a_symbol_font_with_only_a_symbol_cmap_reads_through_the_symbol_encoding() {
        let font = wrap_cmap_subtables(&[(3, 0, format4_symbol_subtable())]);
        let map = parse_truetype_cmap_table(&font, true).expect("a symbol cmap is read");
        assert_eq!(map.mappings.get(&3), Some(&"+".to_string()));
        assert_eq!(map.mappings.get(&4), Some(&"=".to_string()));
        assert_eq!(map.mappings.get(&5), Some(&"\u{2264}".to_string()));
    }

    #[test]
    fn another_symbolic_font_keeps_its_symbol_cmap_unread() {
        // The codes of a Wingdings-like font are not the Symbol encoding's.
        let font = wrap_cmap_subtables(&[(3, 0, format4_symbol_subtable())]);
        assert!(parse_truetype_cmap_table(&font, false).is_none());
    }

    #[test]
    fn a_unicode_subtable_is_preferred_over_the_symbol_one() {
        let font = wrap_cmap_subtables(&[
            (3, 0, format4_symbol_subtable()),
            (3, 1, format4_subtable_ascii_and_pua()),
        ]);
        let map = parse_truetype_cmap_table(&font, true).expect("the Unicode subtable is read");
        assert_eq!(map.mappings.get(&5), Some(&"A".to_string()));
        assert_eq!(map.mappings.get(&4), None);
    }

    #[test]
    fn test_parse_truetype_cmap_table_format12_sole_subtable_is_selected() {
        // (3,10) is the standard real-world platform/encoding pairing for a format-12
        // subtable (Windows Unicode full repertoire, BMP + supplementary planes) — a
        // font is free to carry only this one subtable, with no (3,1)/(0,x) sibling.
        let font = wrap_cmap_subtables(&[(3, 10, format12_subtable_ascii_and_supplementary_pua())]);
        let map = parse_truetype_cmap_table(&font, false)
            .expect("a sole (3,10) format-12 subtable must be selectable, not skipped");
        assert_eq!(map.mappings.get(&5), Some(&"A".to_string()));
        assert_eq!(map.mappings.get(&6), Some(&"B".to_string()));
        assert_eq!(map.mappings.get(&7), Some(&"C".to_string()));
    }

    #[test]
    fn test_parse_truetype_cmap_table_format12_platform0_sole_subtable_is_selected() {
        // (0,4) is the non-Windows pairing for the same full-repertoire format-12
        // subtable — the (3,10)-only fix must not have been platform-3-specific.
        let font = wrap_cmap_subtables(&[(0, 4, format12_subtable_ascii_and_supplementary_pua())]);
        let map = parse_truetype_cmap_table(&font, false)
            .expect("a sole (0,4) format-12 subtable must be selectable, not skipped");
        assert_eq!(map.mappings.get(&5), Some(&"A".to_string()));
    }

    #[test]
    fn test_parse_truetype_cmap_table_format12_drops_supplementary_plane_pua() {
        // U+F0000 is a supplementary-plane PUA codepoint format-4 cannot even encode —
        // only format-12's 32-bit groups reach it. GID 9 must still be dropped by
        // sanitize_unicode's plane-specific PUA filter, same as the BMP PUA case.
        let font = wrap_cmap_subtables(&[(3, 10, format12_subtable_ascii_and_supplementary_pua())]);
        let map = parse_truetype_cmap_table(&font, false).expect("must parse the synthetic font");
        assert_eq!(map.mappings.get(&9), None);
    }

    #[test]
    fn test_parse_truetype_cmap_table_prefers_format12_over_format4() {
        // Per the OpenType spec, a (3,10) subtable is the full-repertoire superset and
        // should be preferred over a sibling (3,1) BMP-only subtable when both exist —
        // the common shape for a font that also needs supplementary-plane coverage.
        // GID 10 ('D') exists only in the format-4 subtable, so its absence here
        // proves format-12 — not format-4 — was the one actually selected.
        let font = wrap_cmap_subtables(&[
            (3, 1, format4_subtable_ascii_and_pua()),
            (3, 10, format12_subtable_ascii_and_supplementary_pua()),
        ]);
        let map = parse_truetype_cmap_table(&font, false).expect("must parse the synthetic font");
        assert_eq!(map.mappings.get(&5), Some(&"A".to_string()));
        assert_eq!(
            map.mappings.get(&10),
            None,
            "format-4's GID 10 must not leak in — format-12 should have won selection"
        );
    }

    #[test]
    fn test_parse_truetype_cmap_table_cut_short_of_its_declared_length_maps_nothing() {
        let font = minimal_truetype_font_with_format4_cmap();
        let cmap_at = 12 + 16;
        for cut in cmap_at + 4..cmap_at + 14 {
            assert!(
                parse_truetype_cmap_table(&font[..cut], false).is_none(),
                "cut at {cut}"
            );
        }
    }

    #[test]
    fn test_parse_cmap_format12_rejects_inverted_range_without_panicking() {
        // A malformed/adversarial embedded font can declare a group whose
        // endCharCode is less than its startCharCode. `end_char - start_char`
        // underflows on that pair (panics in a debug build, wraps to a huge value
        // in release) unless the inverted case is rejected before the subtraction
        // runs — untrusted PDF input reaches this function directly.
        let mut subtable = Vec::new();
        subtable.extend_from_slice(&12u16.to_be_bytes()); // format
        subtable.extend_from_slice(&0u16.to_be_bytes()); // reserved
        subtable.extend_from_slice(&0u32.to_be_bytes()); // length (unused)
        subtable.extend_from_slice(&0u32.to_be_bytes()); // language (unused)
        subtable.extend_from_slice(&1u32.to_be_bytes()); // nGroups
        subtable.extend_from_slice(&0x100u32.to_be_bytes()); // startCharCode
        subtable.extend_from_slice(&0x50u32.to_be_bytes()); // endCharCode < startCharCode
        subtable.extend_from_slice(&1u32.to_be_bytes()); // startGlyphID

        let result = parse_cmap_format12(&subtable);
        assert_eq!(
            result,
            Some(HashMap::new()),
            "an inverted group must be skipped, not panic or fabricate mappings"
        );
    }

    #[test]
    fn test_parse_cmap_format12_glyph_ids_past_u32_max_map_nothing() {
        let mut subtable = Vec::new();
        subtable.extend_from_slice(&12u16.to_be_bytes());
        subtable.extend_from_slice(&[0; 10]);
        subtable.extend_from_slice(&1u32.to_be_bytes());
        subtable.extend_from_slice(&0x41u32.to_be_bytes());
        subtable.extend_from_slice(&0x43u32.to_be_bytes());
        subtable.extend_from_slice(&u32::MAX.to_be_bytes());
        assert_eq!(parse_cmap_format12(&subtable), Some(HashMap::new()));
    }
}
