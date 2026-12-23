//! Pure-Rust player-perspective PNG screenshot renderer for Spellwake AI agents.
//!
//! Renders strictly seat-scoped visual frames (`image/png`) for:
//! - Live match boards (`board` / `seat` / `overview` / `current`), showing own
//!   battlefield, any target opponent's battlefield, stack, life/mana/zones, own
//!   hand, and **only** revealed opponent hand cards from `SeatKnowledgeView`
//!   (hidden opponent hand cards always render as face-down obsidian backs).
//! - Booster / Cube Draft (`draft`), showing the current pack grid and drafted
//!   pool mana curve.
//! - Limited / Sealed Deckbuilding (`deckbuild`), showing mainboard mana-curve
//!   columns, basic land counts, and remaining sideboard/pool.
//! - Bo3 Sideboarding (`sideboard`), showing mainboard vs sideboard columns and
//!   known opponent cards from earlier games.
//!
//! Zero unsafe code, zero browser/GPU dependency, deterministic sub-5ms PNG
//! encoding via `flate2`.

use super::knowledge::SeatKnowledgeView;
use crate::player_wire::{
    ManaColor, ManaSpend, PlayerCharacteristics, PlayerHandle, PlayerObjectIdentity, PlayerPhase,
    PlayerSnapshot, PlayerZoneKind,
};
use base64::Engine as _;
use flate2::{Compression, write::ZlibEncoder};
use serde_json::Value;
use std::{collections::BTreeMap, io::Write};
use uuid::Uuid;

/// Default screenshot canvas width in pixels.
pub const DEFAULT_SCREENSHOT_WIDTH: u32 = 960;
/// Default screenshot canvas height in pixels.
pub const DEFAULT_SCREENSHOT_HEIGHT: u32 = 600;
/// Minimum/maximum canvas bounds enforced at the API boundary.
pub const MIN_SCREENSHOT_WIDTH: u32 = 480;
pub const MAX_SCREENSHOT_WIDTH: u32 = 1600;
pub const MIN_SCREENSHOT_HEIGHT: u32 = 320;
pub const MAX_SCREENSHOT_HEIGHT: u32 = 1080;

/// Rendered screenshot image payload ready for multimodal [`super::provider::AiModelImage`] attachment.
#[derive(Debug, Clone)]
pub struct RenderedScreenshot {
    pub width: u32,
    pub height: u32,
    pub png_bytes: Vec<u8>,
    pub caption: String,
}

impl RenderedScreenshot {
    /// Encode PNG bytes into standard base64 for wire transport.
    #[must_use]
    pub fn to_base64(&self) -> String {
        base64::engine::general_purpose::STANDARD.encode(&self.png_bytes)
    }
}

#[derive(Clone, Copy)]
struct Rgb(u8, u8, u8);

const BG_DARK: Rgb = Rgb(12, 16, 23);
const BG_PANEL: Rgb = Rgb(22, 27, 38);
const BG_CARD: Rgb = Rgb(28, 34, 48);
const BG_CARD_TAPPED: Rgb = Rgb(42, 36, 28);
const BG_CARD_BACK: Rgb = Rgb(18, 22, 32);
const BG_HEADER: Rgb = Rgb(18, 22, 31);
const BORDER_SUBTLE: Rgb = Rgb(62, 68, 84);
const BORDER_GOLD: Rgb = Rgb(215, 183, 124);
const BORDER_REVEALED: Rgb = Rgb(245, 198, 121);
const BORDER_STACK: Rgb = Rgb(138, 178, 240);
const INK_PRIMARY: Rgb = Rgb(238, 231, 219);
const INK_SECONDARY: Rgb = Rgb(176, 170, 158);
const INK_GOLD: Rgb = Rgb(224, 194, 134);
const INK_LIFE: Rgb = Rgb(134, 220, 156);
const INK_WARN: Rgb = Rgb(232, 162, 146);

fn mana_color_rgb(text: &str) -> Rgb {
    let has_w = text.contains("{W}");
    let has_u = text.contains("{U}");
    let has_b = text.contains("{B}");
    let has_r = text.contains("{R}");
    let has_g = text.contains("{G}");
    let count = usize::from(has_w)
        + usize::from(has_u)
        + usize::from(has_b)
        + usize::from(has_r)
        + usize::from(has_g);
    if count > 1 {
        return Rgb(204, 168, 92);
    }
    if has_w {
        Rgb(234, 224, 196)
    } else if has_u {
        Rgb(96, 158, 224)
    } else if has_b {
        Rgb(142, 114, 168)
    } else if has_r {
        Rgb(218, 98, 82)
    } else if has_g {
        Rgb(94, 176, 116)
    } else {
        Rgb(142, 148, 162)
    }
}

struct Canvas {
    width: u32,
    height: u32,
    pixels: Vec<u8>,
}

impl Canvas {
    fn new(width: u32, height: u32, fill: Rgb) -> Self {
        let count = (width as usize).saturating_mul(height as usize);
        let mut pixels = Vec::with_capacity(count.saturating_mul(3));
        for _ in 0..count {
            pixels.push(fill.0);
            pixels.push(fill.1);
            pixels.push(fill.2);
        }
        Self {
            width,
            height,
            pixels,
        }
    }

    fn set_pixel(&mut self, x: i32, y: i32, color: Rgb) {
        if x < 0 || y < 0 {
            return;
        }
        let ux = x as u32;
        let uy = y as u32;
        if ux >= self.width || uy >= self.height {
            return;
        }
        let idx = ((uy as usize) * (self.width as usize) + (ux as usize)) * 3;
        if idx + 2 < self.pixels.len() {
            self.pixels[idx] = color.0;
            self.pixels[idx + 1] = color.1;
            self.pixels[idx + 2] = color.2;
        }
    }

    fn fill_rect(&mut self, x: i32, y: i32, w: i32, h: i32, color: Rgb) {
        if w <= 0 || h <= 0 {
            return;
        }
        let x0 = x.max(0);
        let y0 = y.max(0);
        let x1 = (x + w).min(self.width as i32);
        let y1 = (y + h).min(self.height as i32);
        for py in y0..y1 {
            for px in x0..x1 {
                self.set_pixel(px, py, color);
            }
        }
    }

    fn stroke_rect(&mut self, x: i32, y: i32, w: i32, h: i32, color: Rgb) {
        if w <= 0 || h <= 0 {
            return;
        }
        self.fill_rect(x, y, w, 1, color);
        self.fill_rect(x, y + h - 1, w, 1, color);
        self.fill_rect(x, y, 1, h, color);
        self.fill_rect(x + w - 1, y, 1, h, color);
    }

    // Geometry, palette, and 3 text lines for one self-contained card tile.
    #[allow(clippy::too_many_arguments)]
    fn draw_card_box(
        &mut self,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        bg: Rgb,
        border: Rgb,
        accent: Rgb,
        title: &str,
        sub1: &str,
        sub2: &str,
    ) {
        self.fill_rect(x, y, w, h, bg);
        self.fill_rect(x, y, w, 3, accent);
        self.stroke_rect(x, y, w, h, border);
        let max_chars = ((w - 10).max(6) / 6) as usize;
        self.draw_text(x + 5, y + 7, &truncate(title, max_chars), INK_PRIMARY, 1);
        if !sub1.is_empty() && h >= 28 {
            self.draw_text(x + 5, y + 18, &truncate(sub1, max_chars), INK_GOLD, 1);
        }
        if !sub2.is_empty() && h >= 40 {
            self.draw_text(x + 5, y + 29, &truncate(sub2, max_chars), INK_SECONDARY, 1);
        }
    }

    fn draw_text(&mut self, mut x: i32, y: i32, text: &str, color: Rgb, scale: i32) {
        let s = scale.max(1);
        for ch in text.chars() {
            let glyph = glyph_5x7(ch);
            for (row, bits) in glyph.iter().enumerate() {
                for col in 0..5 {
                    if (bits >> (4 - col)) & 1 == 1 {
                        self.fill_rect(x + col * s, y + (row as i32) * s, s, s, color);
                    }
                }
            }
            x += 6 * s;
            if x >= self.width as i32 {
                break;
            }
        }
    }

    fn encode_png(&self) -> Vec<u8> {
        let mut raw = Vec::with_capacity((self.height as usize) * (1 + (self.width as usize) * 3));
        let stride = (self.width as usize) * 3;
        for row in 0..(self.height as usize) {
            raw.push(0); // filter type 0 (None)
            let start = row * stride;
            raw.extend_from_slice(&self.pixels[start..start + stride]);
        }

        let mut encoder = ZlibEncoder::new(Vec::new(), Compression::fast());
        let _ = encoder.write_all(&raw);
        let compressed = encoder.finish().unwrap_or_default();

        let mut out = Vec::with_capacity(64 + compressed.len());
        out.extend_from_slice(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]);

        let mut ihdr = Vec::with_capacity(13);
        ihdr.extend_from_slice(&self.width.to_be_bytes());
        ihdr.extend_from_slice(&self.height.to_be_bytes());
        ihdr.push(8); // bit depth
        ihdr.push(2); // RGB truecolor
        ihdr.push(0); // compression
        ihdr.push(0); // filter
        ihdr.push(0); // interlace
        write_png_chunk(&mut out, b"IHDR", &ihdr);
        write_png_chunk(&mut out, b"IDAT", &compressed);
        write_png_chunk(&mut out, b"IEND", &[]);
        out
    }
}

fn write_png_chunk(out: &mut Vec<u8>, chunk_type: &[u8; 4], data: &[u8]) {
    let len = u32::try_from(data.len()).unwrap_or(u32::MAX);
    out.extend_from_slice(&len.to_be_bytes());
    out.extend_from_slice(chunk_type);
    out.extend_from_slice(data);
    let crc = crc32_ieee(chunk_type, data);
    out.extend_from_slice(&crc.to_be_bytes());
}

fn crc32_ieee(chunk_type: &[u8; 4], data: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    for &b in chunk_type.iter().chain(data.iter()) {
        crc ^= u32::from(b);
        for _ in 0..8 {
            if crc & 1 == 1 {
                crc = (crc >> 1) ^ 0xEDB8_8320;
            } else {
                crc >>= 1;
            }
        }
    }
    !crc
}

fn truncate(s: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }
    let count = s.chars().count();
    if count <= max_chars {
        return s.to_owned();
    }
    let mut out: String = s.chars().take(max_chars.saturating_sub(1)).collect();
    out.push('.');
    out
}

fn clamp_dims(width: Option<u32>, height: Option<u32>) -> (u32, u32) {
    let w = width
        .unwrap_or(DEFAULT_SCREENSHOT_WIDTH)
        .clamp(MIN_SCREENSHOT_WIDTH, MAX_SCREENSHOT_WIDTH);
    let h = height
        .unwrap_or(DEFAULT_SCREENSHOT_HEIGHT)
        .clamp(MIN_SCREENSHOT_HEIGHT, MAX_SCREENSHOT_HEIGHT);
    (w, h)
}

fn phase_label(phase: PlayerPhase) -> &'static str {
    match phase {
        PlayerPhase::Beginning => "BEGINNING",
        PlayerPhase::PrecombatMain => "MAIN 1",
        PlayerPhase::Combat => "COMBAT",
        PlayerPhase::PostcombatMain => "MAIN 2",
        PlayerPhase::Ending => "ENDING",
    }
}

fn chars_of(identity: &PlayerObjectIdentity) -> Option<&PlayerCharacteristics> {
    match identity {
        PlayerObjectIdentity::Known {
            characteristics, ..
        } => Some(characteristics),
        PlayerObjectIdentity::Concealed {} => None,
    }
}

fn short_pt(c: &PlayerCharacteristics) -> String {
    match (&c.printed_power, &c.printed_toughness) {
        (Some(p), Some(t)) => format!("{p}/{t}"),
        _ => match &c.printed_loyalty {
            Some(l) => format!("L:{l}"),
            None => String::new(),
        },
    }
}

fn format_mana_pool(pool: &[ManaSpend]) -> String {
    let mut w = 0u64;
    let mut u = 0u64;
    let mut b = 0u64;
    let mut r = 0u64;
    let mut g = 0u64;
    let mut c = 0u64;
    for spend in pool {
        let amt: u64 = String::from(spend.amount.clone()).parse().unwrap_or(0);
        match spend.color {
            ManaColor::White => w = w.saturating_add(amt),
            ManaColor::Blue => u = u.saturating_add(amt),
            ManaColor::Black => b = b.saturating_add(amt),
            ManaColor::Red => r = r.saturating_add(amt),
            ManaColor::Green => g = g.saturating_add(amt),
            ManaColor::Colourless => c = c.saturating_add(amt),
        }
    }
    format!("W{w} U{u} B{b} R{r} G{g} C{c}")
}

/// Render a strictly seat-scoped live match board PNG from `PlayerSnapshot` and
/// `SeatKnowledgeView`.
///
/// - When `target_seat_id` is `Some(seat)` and `seat != snapshot.viewer_seat_id`,
///   the top pane focuses on that specific opponent's board and revealed hand
///   cards while keeping hidden opponent hand cards strictly face-down.
/// - When `overview` is `true`, all opponent boards are summarized in the top pane.
#[must_use]
pub fn render_board_screenshot(
    snapshot: &PlayerSnapshot,
    knowledge: &SeatKnowledgeView,
    target_seat_id: Option<Uuid>,
    overview: bool,
    width: Option<u32>,
    height: Option<u32>,
) -> RenderedScreenshot {
    let (w, h) = clamp_dims(width, height);
    let mut canvas = Canvas::new(w, h, BG_DARK);

    let viewer_id = snapshot.viewer_seat_id;
    let focus_opp = if overview {
        None
    } else {
        target_seat_id.filter(|&id| id != viewer_id).or_else(|| {
            snapshot
                .players
                .iter()
                .find(|p| p.seat_id != viewer_id)
                .map(|p| p.seat_id)
        })
    };

    // Map each zone handle to its PlayerZoneKind for O(log N) lookups.
    let zone_kinds: BTreeMap<PlayerHandle, PlayerZoneKind> = snapshot
        .zones
        .iter()
        .map(|z| (z.handle().clone(), z.zone_type()))
        .collect();

    // Header bar
    canvas.fill_rect(0, 0, w as i32, 34, BG_HEADER);
    canvas.fill_rect(0, 33, w as i32, 1, BORDER_GOLD);

    let turn_str = snapshot
        .turn
        .as_ref()
        .map(|t| {
            let prio = if t.priority_seat_ids.contains(&viewer_id) {
                "YOU"
            } else {
                "OPP"
            };
            format!(
                "TURN {} | {} | PRIO:{}",
                String::from(t.number.clone()),
                phase_label(t.phase),
                prio
            )
        })
        .unwrap_or_else(|| "MATCH ENDED".to_owned());
    let view_label = if overview {
        "OVERVIEW"
    } else if let Some(tid) = target_seat_id {
        if tid == viewer_id {
            "YOUR BOARD"
        } else {
            "OPPONENT BOARD"
        }
    } else {
        "PLAYER VIEW"
    };
    canvas.draw_text(12, 11, &format!("SPELLWAKE | {turn_str}"), INK_GOLD, 1);
    canvas.draw_text((w as i32) - 140, 11, view_label, INK_PRIMARY, 1);

    let pad = 10;
    let body_top = 42;
    let body_h = (h as i32) - body_top - pad;
    let has_stack = !snapshot.stack.is_empty();
    let stack_h = if has_stack { 64 } else { 0 };
    let opp_h = ((body_h - stack_h - 14) * 46) / 100;
    let you_top = body_top + opp_h + stack_h + 12;
    let you_h = (h as i32) - you_top - pad;

    // Top pane: Opponent / Target seat (or multi-opponent overview)
    canvas.fill_rect(pad, body_top, (w as i32) - pad * 2, opp_h, BG_PANEL);
    canvas.stroke_rect(pad, body_top, (w as i32) - pad * 2, opp_h, BORDER_SUBTLE);

    let opp_seats: Vec<_> = if let Some(target) = focus_opp {
        snapshot
            .players
            .iter()
            .filter(|p| p.seat_id == target)
            .collect()
    } else {
        snapshot
            .players
            .iter()
            .filter(|p| p.seat_id != viewer_id)
            .collect()
    };

    let mut caption_parts = vec![format!("{view_label}: {turn_str}")];

    if let Some(primary_opp) = opp_seats.first() {
        let opp_id = primary_opp.seat_id;
        let opp_life = String::from(primary_opp.life.clone());
        let opp_hand_count: usize = String::from(primary_opp.hand_count.clone())
            .parse()
            .unwrap_or(0);
        let opp_lib_count = String::from(primary_opp.library_count.clone());
        let opp_gy_count = snapshot
            .zones
            .iter()
            .find(|z| {
                z.zone_type() == PlayerZoneKind::Graveyard && z.owner_seat_id() == Some(opp_id)
            })
            .map(|z| z.objects().len())
            .unwrap_or(0);
        let opp_header = format!(
            "OPPONENT ({}) | LIFE:{} | HAND:{} | LIB:{} | GY:{}",
            &opp_id.to_string()[..8],
            opp_life,
            opp_hand_count,
            opp_lib_count,
            opp_gy_count
        );
        canvas.draw_text(pad + 10, body_top + 8, &opp_header, INK_LIFE, 1);
        caption_parts.push(format!("Opp life {opp_life}, hand {opp_hand_count}"));

        // Opponent hand strip: face-up ONLY for cards in SeatKnowledgeView.known_opponent_hand!
        let known_opp_cards: Vec<_> = knowledge
            .known_opponent_hand
            .iter()
            .filter(|k| k.owner_seat_id == opp_id)
            .collect();
        let hidden_hand_count = opp_hand_count.saturating_sub(known_opp_cards.len());
        let hand_y = body_top + 22;
        let mut hx = pad + 10;
        for (idx, known) in known_opp_cards.iter().take(6).enumerate() {
            let cw = 116;
            if hx + cw > (w as i32) - pad - 8 {
                break;
            }
            let mana = known.characteristics.mana_cost.as_deref().unwrap_or("");
            canvas.draw_card_box(
                hx,
                hand_y,
                cw,
                34,
                BG_CARD,
                BORDER_REVEALED,
                mana_color_rgb(mana),
                &known.characteristics.name,
                &format!("[oh{}] {mana}", idx + 1),
                "",
            );
            hx += cw + 6;
        }
        for _ in 0..hidden_hand_count.min(8) {
            let cw = 28;
            if hx + cw > (w as i32) - pad - 8 {
                break;
            }
            canvas.fill_rect(hx, hand_y, cw, 34, BG_CARD_BACK);
            canvas.stroke_rect(hx, hand_y, cw, 34, BORDER_SUBTLE);
            canvas.draw_text(hx + 10, hand_y + 13, "?", INK_SECONDARY, 1);
            hx += cw + 4;
        }

        // Opponent battlefield permanents
        let opp_perms: Vec<_> = snapshot
            .visible_objects
            .iter()
            .filter(|o| {
                zone_kinds.get(&o.zone) == Some(&PlayerZoneKind::Battlefield)
                    && o.controller_seat_id == Some(opp_id)
            })
            .collect();
        let bf_y = body_top + 64;
        draw_permanent_grid(
            &mut canvas,
            pad + 10,
            bf_y,
            (w as i32) - pad * 2 - 20,
            (opp_h - 70).max(40),
            &opp_perms,
            "e",
        );
        caption_parts.push(format!(
            "Opp battlefield {} permanents ({} known in hand)",
            opp_perms.len(),
            known_opp_cards.len()
        ));
    }

    // Center stack banner when spells/abilities are on the stack
    if has_stack {
        let stack_y = body_top + opp_h + 6;
        canvas.fill_rect(pad, stack_y, (w as i32) - pad * 2, stack_h, BG_HEADER);
        canvas.stroke_rect(pad, stack_y, (w as i32) - pad * 2, stack_h, BORDER_STACK);
        canvas.draw_text(
            pad + 10,
            stack_y + 7,
            "STACK (TOP -> BOTTOM)",
            BORDER_STACK,
            1,
        );
        let mut sx = pad + 10;
        for (idx, item) in snapshot.stack.iter().take(6).enumerate() {
            let cw = 142;
            if sx + cw > (w as i32) - pad - 8 {
                break;
            }
            let owner_tag = if item.controller_seat_id == viewer_id {
                "YOU"
            } else {
                "OPP"
            };
            canvas.draw_card_box(
                sx,
                stack_y + 20,
                cw,
                38,
                BG_CARD,
                BORDER_STACK,
                BORDER_STACK,
                &item.label,
                &format!("[st{}] {owner_tag}", idx + 1),
                "",
            );
            sx += cw + 6;
        }
        caption_parts.push(format!("Stack: {} item(s)", snapshot.stack.len()));
    }

    // Bottom pane: Viewer's own battlefield + own hand
    canvas.fill_rect(pad, you_top, (w as i32) - pad * 2, you_h, BG_PANEL);
    canvas.stroke_rect(pad, you_top, (w as i32) - pad * 2, you_h, BORDER_GOLD);

    if let Some(you) = snapshot.players.iter().find(|p| p.seat_id == viewer_id) {
        let your_life = String::from(you.life.clone());
        let your_lib = String::from(you.library_count.clone());
        let your_gy = snapshot
            .zones
            .iter()
            .find(|z| {
                z.zone_type() == PlayerZoneKind::Graveyard && z.owner_seat_id() == Some(viewer_id)
            })
            .map(|z| z.objects().len())
            .unwrap_or(0);
        let mana_str = format_mana_pool(&you.mana_pool);
        let your_header = format!(
            "YOU ({}) | LIFE:{} | MANA:[{}] | LIB:{} | GY:{}",
            &viewer_id.to_string()[..8],
            your_life,
            mana_str,
            your_lib,
            your_gy
        );
        canvas.draw_text(pad + 10, you_top + 8, &your_header, INK_GOLD, 1);

        let your_perms: Vec<_> = snapshot
            .visible_objects
            .iter()
            .filter(|o| {
                zone_kinds.get(&o.zone) == Some(&PlayerZoneKind::Battlefield)
                    && o.controller_seat_id == Some(viewer_id)
            })
            .collect();
        let bf_h = ((you_h - 30) * 58) / 100;
        draw_permanent_grid(
            &mut canvas,
            pad + 10,
            you_top + 24,
            (w as i32) - pad * 2 - 20,
            bf_h.max(46),
            &your_perms,
            "b",
        );

        // Viewer's own hand strip
        let hand_y = you_top + 28 + bf_h.max(46);
        let hand_h = (you_top + you_h - hand_y - 8).max(40);
        let your_hand: Vec<_> = snapshot
            .visible_objects
            .iter()
            .filter(|o| {
                zone_kinds.get(&o.zone) == Some(&PlayerZoneKind::Hand)
                    && o.owner_seat_id == viewer_id
            })
            .collect();
        canvas.draw_text(
            pad + 10,
            hand_y - 11,
            &format!("YOUR HAND ({})", your_hand.len()),
            INK_SECONDARY,
            1,
        );
        let mut hx = pad + 10;
        for (idx, card) in your_hand.iter().take(8).enumerate() {
            let cw = 110;
            if hx + cw > (w as i32) - pad - 8 {
                break;
            }
            if let Some(ch) = chars_of(&card.identity) {
                let mana = ch.mana_cost.as_deref().unwrap_or("");
                let pt = short_pt(ch);
                let line2 = if pt.is_empty() {
                    ch.type_line.clone()
                } else {
                    format!("{pt} {}", ch.type_line)
                };
                canvas.draw_card_box(
                    hx,
                    hand_y,
                    cw,
                    hand_h.min(48),
                    BG_CARD,
                    BORDER_GOLD,
                    mana_color_rgb(mana),
                    &ch.name,
                    &format!("[h{}] {mana}", idx + 1),
                    &line2,
                );
            }
            hx += cw + 6;
        }
        caption_parts.push(format!(
            "Your life {your_life}, {} permanents, {} in hand",
            your_perms.len(),
            your_hand.len()
        ));
    }

    RenderedScreenshot {
        width: w,
        height: h,
        png_bytes: canvas.encode_png(),
        caption: caption_parts.join(" | "),
    }
}

fn draw_permanent_grid(
    canvas: &mut Canvas,
    x: i32,
    y: i32,
    area_w: i32,
    area_h: i32,
    perms: &[&crate::player_wire::PlayerObject],
    prefix: &str,
) {
    if perms.is_empty() {
        canvas.draw_text(x + 4, y + 8, "(empty battlefield)", INK_SECONDARY, 1);
        return;
    }
    let card_w = 128;
    let card_h = 44;
    let gap = 6;
    let cols = ((area_w + gap) / (card_w + gap)).max(1) as usize;
    let max_rows = ((area_h + gap) / (card_h + gap)).max(1) as usize;
    let max_cards = cols * max_rows;
    for (idx, perm) in perms.iter().take(max_cards).enumerate() {
        let col = (idx % cols) as i32;
        let row = (idx / cols) as i32;
        let cx = x + col * (card_w + gap);
        let cy = y + row * (card_h + gap);
        let bg = if perm.tapped { BG_CARD_TAPPED } else { BG_CARD };
        let border = if perm.tapped { INK_WARN } else { BORDER_SUBTLE };
        let (title, mana, pt) = match chars_of(&perm.identity) {
            Some(ch) => (
                ch.name.as_str(),
                ch.mana_cost.as_deref().unwrap_or(""),
                short_pt(ch),
            ),
            None => ("Face-down", "", "2/2".to_owned()),
        };
        let tap_tag = if perm.tapped { "[T] " } else { "" };
        let sub1 = format!("[{prefix}{}] {tap_tag}{pt}", idx + 1);
        let dmg_tag = if String::from(perm.damage_marked.clone()) != "0" {
            format!("DMG:{}", String::from(perm.damage_marked.clone()))
        } else if !perm.counters.is_empty() {
            format!("CTR:{}", perm.counters.len())
        } else {
            mana.to_owned()
        };
        canvas.draw_card_box(
            cx,
            cy,
            card_w,
            card_h,
            bg,
            border,
            mana_color_rgb(mana),
            title,
            &sub1,
            &dmg_tag,
        );
    }
}

fn parse_mana_value_from_cost(cost: &str) -> u64 {
    let mut total = 0u64;
    let mut rest = cost;
    while let Some(open) = rest.find('{') {
        rest = &rest[open + 1..];
        let Some(close) = rest.find('}') else {
            break;
        };
        let sym = rest[..close].trim();
        rest = &rest[close + 1..];
        if let Ok(num) = sym.parse::<u64>() {
            total = total.saturating_add(num);
        } else if !sym.is_empty()
            && !sym.eq_ignore_ascii_case("x")
            && !sym.eq_ignore_ascii_case("y")
        {
            total = total.saturating_add(1);
        }
    }
    total
}

fn card_mana_value(card: &Value) -> u64 {
    if let Some(mv) = card.get("manaValue").and_then(Value::as_u64) {
        return mv;
    }
    if let Some(mv_f) = card.get("manaValue").and_then(Value::as_f64) {
        return mv_f.max(0.0).round() as u64;
    }
    card.get("manaCost")
        .and_then(Value::as_str)
        .map(parse_mana_value_from_cost)
        .unwrap_or(0)
}

/// Render a player-perspective Draft screenshot (`pack` grid + drafted `pool` curve).
#[must_use]
pub fn render_draft_screenshot(
    context: &Value,
    width: Option<u32>,
    height: Option<u32>,
) -> RenderedScreenshot {
    let (w, h) = clamp_dims(width, height);
    let mut canvas = Canvas::new(w, h, BG_DARK);

    let pack_num = context
        .get("packNumber")
        .and_then(Value::as_u64)
        .unwrap_or(1);
    let pick_num = context
        .get("pickNumber")
        .and_then(Value::as_u64)
        .unwrap_or(1);
    let direction = context
        .get("passDirection")
        .and_then(Value::as_str)
        .unwrap_or("left")
        .to_ascii_uppercase();
    let pack = context
        .get("pack")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let pool = context
        .get("pool")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);

    let burn_required = context
        .get("burnRequired")
        .and_then(Value::as_bool)
        .unwrap_or(false)
        || context
            .get("pickMode")
            .and_then(Value::as_str)
            .is_some_and(|m| m == "pick_and_burn");

    canvas.fill_rect(0, 0, w as i32, 34, BG_HEADER);
    canvas.fill_rect(0, 33, w as i32, 1, BORDER_GOLD);
    let mode_tag = if burn_required { " | PICK & BURN" } else { "" };
    let header = format!(
        "SPELLWAKE DRAFT{mode_tag} | PACK {pack_num} PICK {pick_num} | PASS {direction} | PACK:{} POOL:{}",
        pack.len(),
        pool.len()
    );
    canvas.draw_text(12, 11, &header, INK_GOLD, 1);

    let pad = 10;
    let pool_w = 240;
    let pack_w = (w as i32) - pad * 3 - pool_w;
    let panel_y = 44;
    let panel_h = (h as i32) - panel_y - pad;

    // Left: Current Pack Grid
    canvas.fill_rect(pad, panel_y, pack_w, panel_h, BG_PANEL);
    canvas.stroke_rect(pad, panel_y, pack_w, panel_h, BORDER_SUBTLE);
    canvas.draw_text(
        pad + 10,
        panel_y + 8,
        "CURRENT BOOSTER PACK",
        INK_PRIMARY,
        1,
    );

    let card_w = 132;
    let card_h = 56;
    let gap = 8;
    let cols = ((pack_w - 20 + gap) / (card_w + gap)).max(1) as usize;
    for (idx, card) in pack.iter().take(15).enumerate() {
        let col = (idx % cols) as i32;
        let row = (idx / cols) as i32;
        let cx = pad + 10 + col * (card_w + gap);
        let cy = panel_y + 26 + row * (card_h + gap);
        if cy + card_h > panel_y + panel_h - 6 {
            break;
        }
        let name = card.get("name").and_then(Value::as_str).unwrap_or("Card");
        let mana = card.get("manaCost").and_then(Value::as_str).unwrap_or("");
        let rarity = card
            .get("rarity")
            .and_then(Value::as_str)
            .unwrap_or("C")
            .chars()
            .next()
            .unwrap_or('C')
            .to_ascii_uppercase();
        let type_line = card.get("typeLine").and_then(Value::as_str).unwrap_or("");
        let border = if rarity == 'M' || rarity == 'R' {
            BORDER_GOLD
        } else {
            BORDER_SUBTLE
        };
        canvas.draw_card_box(
            cx,
            cy,
            card_w,
            card_h,
            BG_CARD,
            border,
            mana_color_rgb(mana),
            name,
            &format!("[p{}] ({rarity}) {mana}", idx + 1),
            type_line,
        );
    }

    // Right: Drafted Pool Summary + Curve
    let rx = pad * 2 + pack_w;
    canvas.fill_rect(rx, panel_y, pool_w, panel_h, BG_PANEL);
    canvas.stroke_rect(rx, panel_y, pool_w, panel_h, BORDER_GOLD);
    canvas.draw_text(
        rx + 10,
        panel_y + 8,
        &format!("DRAFTED POOL ({})", pool.len()),
        INK_GOLD,
        1,
    );

    let mut curve = [0u32; 7];
    for card in pool {
        let mv = card_mana_value(card).min(6) as usize;
        curve[mv] += 1;
    }
    let bar_base_y = panel_y + 92;
    let max_bar = curve.iter().copied().max().unwrap_or(1).max(1);
    for (mv, &count) in curve.iter().enumerate() {
        let bx = rx + 14 + (mv as i32) * 30;
        let bh = ((count * 52) / max_bar) as i32;
        canvas.fill_rect(bx, bar_base_y - bh, 20, bh, BORDER_GOLD);
        let label = if mv == 6 {
            "6+".to_owned()
        } else {
            mv.to_string()
        };
        canvas.draw_text(bx + 3, bar_base_y + 4, &label, INK_SECONDARY, 1);
    }

    let mut ly = panel_y + 114;
    for card in pool.iter().take(24) {
        if ly + 12 > panel_y + panel_h - 6 {
            break;
        }
        let name = card.get("name").and_then(Value::as_str).unwrap_or("Card");
        let mana = card.get("manaCost").and_then(Value::as_str).unwrap_or("");
        canvas.draw_text(
            rx + 10,
            ly,
            &truncate(&format!("{name} {mana}"), 35),
            INK_PRIMARY,
            1,
        );
        ly += 13;
    }

    RenderedScreenshot {
        width: w,
        height: h,
        png_bytes: canvas.encode_png(),
        caption: format!(
            "Draft Pack {pack_num} Pick {pick_num} ({direction}): {} cards in pack, {} drafted in pool",
            pack.len(),
            pool.len()
        ),
    }
}

/// Render a player-perspective Limited / Sealed Deckbuild screenshot.
#[must_use]
pub fn render_deckbuild_screenshot(
    context: &Value,
    width: Option<u32>,
    height: Option<u32>,
) -> RenderedScreenshot {
    let (w, h) = clamp_dims(width, height);
    let mut canvas = Canvas::new(w, h, BG_DARK);

    let min_deck = context
        .get("minDeckSize")
        .and_then(Value::as_u64)
        .unwrap_or(40);
    let main = context
        .get("mainboard")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let side = context
        .get("sideboard")
        .and_then(Value::as_array)
        .or_else(|| context.get("pool").and_then(Value::as_array))
        .map(Vec::as_slice)
        .unwrap_or(&[]);

    canvas.fill_rect(0, 0, w as i32, 34, BG_HEADER);
    canvas.fill_rect(0, 33, w as i32, 1, BORDER_GOLD);
    canvas.draw_text(
        12,
        11,
        &format!(
            "SPELLWAKE LIMITED DECKBUILD | MAIN:{}/{min_deck} | POOL/SIDE:{}",
            main.len(),
            side.len()
        ),
        INK_GOLD,
        1,
    );

    let pad = 10;
    let main_h = ((h as i32) - 62) * 62 / 100;
    let side_y = 44 + main_h + 10;
    let side_h = (h as i32) - side_y - pad;

    // Top: Mainboard grouped by mana value columns (0-1, 2, 3, 4, 5, 6+, Lands)
    canvas.fill_rect(pad, 44, (w as i32) - pad * 2, main_h, BG_PANEL);
    canvas.stroke_rect(pad, 44, (w as i32) - pad * 2, main_h, BORDER_GOLD);

    let mut buckets: BTreeMap<usize, Vec<(String, String)>> = BTreeMap::new();
    for card in main {
        let name = card
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("Card")
            .to_owned();
        let mana = card
            .get("manaCost")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let is_land = card
            .get("typeLine")
            .and_then(Value::as_str)
            .is_some_and(|t| t.to_ascii_lowercase().contains("land"));
        let mv = if is_land {
            6
        } else {
            card_mana_value(card).saturating_sub(1).min(5) as usize
        };
        buckets.entry(mv).or_default().push((name, mana));
    }

    let labels = ["MV 0-1", "MV 2", "MV 3", "MV 4", "MV 5", "MV 6+", "LANDS"];
    let col_w = ((w as i32) - pad * 2 - 20) / 7;
    for (idx, label) in labels.iter().enumerate() {
        let cx = pad + 10 + (idx as i32) * col_w;
        let items = buckets.get(&idx).map(Vec::as_slice).unwrap_or(&[]);
        canvas.draw_text(cx, 52, &format!("{label} ({})", items.len()), INK_GOLD, 1);
        let mut cy = 68;
        for (name, mana) in items.iter().take(16) {
            if cy + 16 > 44 + main_h - 6 {
                break;
            }
            canvas.fill_rect(cx, cy, col_w - 6, 14, BG_CARD);
            canvas.fill_rect(cx, cy, 3, 14, mana_color_rgb(mana));
            let max_c = ((col_w - 14).max(4) / 6) as usize;
            canvas.draw_text(cx + 5, cy + 3, &truncate(name, max_c), INK_PRIMARY, 1);
            cy += 16;
        }
    }

    // Bottom: Remaining Sideboard / Sealed Pool
    canvas.fill_rect(pad, side_y, (w as i32) - pad * 2, side_h, BG_PANEL);
    canvas.stroke_rect(pad, side_y, (w as i32) - pad * 2, side_h, BORDER_SUBTLE);
    canvas.draw_text(
        pad + 10,
        side_y + 8,
        &format!("SIDEBOARD / AVAILABLE POOL ({})", side.len()),
        INK_SECONDARY,
        1,
    );
    let mut sx = pad + 10;
    let mut sy = side_y + 24;
    let tile_w = 148;
    for card in side.iter().take(36) {
        if sx + tile_w > (w as i32) - pad - 8 {
            sx = pad + 10;
            sy += 18;
        }
        if sy + 16 > side_y + side_h - 6 {
            break;
        }
        let name = card.get("name").and_then(Value::as_str).unwrap_or("Card");
        let mana = card.get("manaCost").and_then(Value::as_str).unwrap_or("");
        canvas.fill_rect(sx, sy, tile_w - 4, 15, BG_CARD);
        canvas.fill_rect(sx, sy, 3, 15, mana_color_rgb(mana));
        canvas.draw_text(sx + 6, sy + 4, &truncate(name, 21), INK_PRIMARY, 1);
        sx += tile_w;
    }

    RenderedScreenshot {
        width: w,
        height: h,
        png_bytes: canvas.encode_png(),
        caption: format!(
            "Limited Deckbuild: {} mainboard (min {min_deck}), {} sideboard/pool cards",
            main.len(),
            side.len()
        ),
    }
}

/// Render a player-perspective Bo3 Sideboarding screenshot.
#[must_use]
pub fn render_sideboard_screenshot(
    context: &Value,
    width: Option<u32>,
    height: Option<u32>,
) -> RenderedScreenshot {
    let (w, h) = clamp_dims(width, height);
    let mut canvas = Canvas::new(w, h, BG_DARK);

    let main = context
        .get("mainboard")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let side = context
        .get("sideboard")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let opp_seen = context
        .get("opponentSeenCards")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let min_main = context
        .get("minimumMain")
        .or_else(|| context.get("minDeckSize"))
        .and_then(Value::as_u64)
        .unwrap_or(60);

    canvas.fill_rect(0, 0, w as i32, 34, BG_HEADER);
    canvas.fill_rect(0, 33, w as i32, 1, BORDER_GOLD);
    canvas.draw_text(
        12,
        11,
        &format!(
            "SPELLWAKE SIDEBOARD | MAIN:{} (MIN {min_main}) | SIDEBOARD:{} | OPP SEEN:{}",
            main.len(),
            side.len(),
            opp_seen.len()
        ),
        INK_GOLD,
        1,
    );

    let pad = 10;
    let col_w = ((w as i32) - pad * 4) / 3;
    let top = 44;
    let col_h = (h as i32) - top - pad;

    let panels = [
        ("MAIN DECK", main, BORDER_GOLD),
        ("SIDEBOARD", side, BORDER_SUBTLE),
        ("OPPONENT SEEN CARDS", opp_seen, BORDER_STACK),
    ];

    for (idx, (title, list, border)) in panels.iter().enumerate() {
        let px = pad + (idx as i32) * (col_w + pad);
        canvas.fill_rect(px, top, col_w, col_h, BG_PANEL);
        canvas.stroke_rect(px, top, col_w, col_h, *border);
        canvas.draw_text(
            px + 10,
            top + 8,
            &format!("{title} ({})", list.len()),
            *border,
            1,
        );
        let mut cy = top + 26;
        for item in list.iter().take(32) {
            if cy + 15 > top + col_h - 6 {
                break;
            }
            let (name, qty, mana) = if let Some(s) = item.as_str() {
                (s.to_owned(), 1u64, String::new())
            } else {
                (
                    item.get("name")
                        .and_then(Value::as_str)
                        .unwrap_or("Card")
                        .to_owned(),
                    item.get("quantity").and_then(Value::as_u64).unwrap_or(1),
                    item.get("manaCost")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_owned(),
                )
            };
            canvas.fill_rect(px + 8, cy, col_w - 16, 14, BG_CARD);
            canvas.fill_rect(px + 8, cy, 3, 14, mana_color_rgb(&mana));
            let label = if qty > 1 {
                format!("{qty}x {name}")
            } else {
                name
            };
            let max_c = ((col_w - 28).max(6) / 6) as usize;
            canvas.draw_text(px + 14, cy + 3, &truncate(&label, max_c), INK_PRIMARY, 1);
            cy += 16;
        }
    }

    RenderedScreenshot {
        width: w,
        height: h,
        png_bytes: canvas.encode_png(),
        caption: format!(
            "Sideboard: {} mainboard entries, {} sideboard entries, {} opponent seen cards",
            main.len(),
            side.len(),
            opp_seen.len()
        ),
    }
}

/// Compact 5x7 uppercase/ASCII bitmap font for sharp text legibility in PNGs.
fn glyph_5x7(ch: char) -> [u8; 7] {
    match ch.to_ascii_uppercase() {
        'A' => [0x0E, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'B' => [0x1E, 0x11, 0x11, 0x1E, 0x11, 0x11, 0x1E],
        'C' => [0x0E, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0E],
        'D' => [0x1C, 0x12, 0x11, 0x11, 0x11, 0x12, 0x1C],
        'E' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x1F],
        'F' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x10],
        'G' => [0x0E, 0x11, 0x10, 0x17, 0x11, 0x11, 0x0E],
        'H' => [0x11, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'I' => [0x0E, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0E],
        'J' => [0x07, 0x02, 0x02, 0x02, 0x12, 0x12, 0x0C],
        'K' => [0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11],
        'L' => [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1F],
        'M' => [0x11, 0x1B, 0x15, 0x15, 0x11, 0x11, 0x11],
        'N' => [0x11, 0x19, 0x15, 0x13, 0x11, 0x11, 0x11],
        'O' => [0x0E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'P' => [0x1E, 0x11, 0x11, 0x1E, 0x10, 0x10, 0x10],
        'Q' => [0x0E, 0x11, 0x11, 0x11, 0x15, 0x12, 0x0D],
        'R' => [0x1E, 0x11, 0x11, 0x1E, 0x14, 0x12, 0x11],
        'S' => [0x0F, 0x10, 0x10, 0x0E, 0x01, 0x01, 0x1E],
        'T' => [0x1F, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        'U' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'V' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x0A, 0x04],
        'W' => [0x11, 0x11, 0x11, 0x15, 0x15, 0x1B, 0x11],
        'X' => [0x11, 0x11, 0x0A, 0x04, 0x0A, 0x11, 0x11],
        'Y' => [0x11, 0x11, 0x0A, 0x04, 0x04, 0x04, 0x04],
        'Z' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x10, 0x1F],
        '0' => [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E],
        '1' => [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E],
        '2' => [0x0E, 0x11, 0x01, 0x06, 0x08, 0x10, 0x1F],
        '3' => [0x1E, 0x01, 0x01, 0x0E, 0x01, 0x01, 0x1E],
        '4' => [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02],
        '5' => [0x1F, 0x10, 0x10, 0x1E, 0x01, 0x01, 0x1E],
        '6' => [0x0E, 0x10, 0x10, 0x1E, 0x11, 0x11, 0x0E],
        '7' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
        '8' => [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E],
        '9' => [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x01, 0x0E],
        ':' => [0x00, 0x04, 0x04, 0x00, 0x04, 0x04, 0x00],
        '.' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x06, 0x06],
        ',' => [0x00, 0x00, 0x00, 0x00, 0x04, 0x04, 0x08],
        '-' => [0x00, 0x00, 0x00, 0x1F, 0x00, 0x00, 0x00],
        '+' => [0x00, 0x04, 0x04, 0x1F, 0x04, 0x04, 0x00],
        '/' => [0x01, 0x02, 0x02, 0x04, 0x08, 0x08, 0x10],
        '|' => [0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        '(' => [0x02, 0x04, 0x08, 0x08, 0x08, 0x04, 0x02],
        ')' => [0x08, 0x04, 0x02, 0x02, 0x02, 0x04, 0x08],
        '[' => [0x0E, 0x08, 0x08, 0x08, 0x08, 0x08, 0x0E],
        ']' => [0x0E, 0x02, 0x02, 0x02, 0x02, 0x02, 0x0E],
        '{' => [0x06, 0x04, 0x04, 0x08, 0x04, 0x04, 0x06],
        '}' => [0x0C, 0x04, 0x04, 0x02, 0x04, 0x04, 0x0C],
        '?' => [0x0E, 0x11, 0x01, 0x02, 0x04, 0x00, 0x04],
        '!' => [0x04, 0x04, 0x04, 0x04, 0x04, 0x00, 0x04],
        '>' => [0x10, 0x08, 0x04, 0x02, 0x04, 0x08, 0x10],
        '\'' => [0x04, 0x04, 0x08, 0x00, 0x00, 0x00, 0x00],
        ' ' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00],
        _ => [0x00, 0x00, 0x00, 0x0E, 0x00, 0x00, 0x00],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn renders_valid_png_for_draft_deckbuild_and_sideboard() {
        let draft = render_draft_screenshot(
            &json!({
                "packNumber": 1,
                "pickNumber": 2,
                "passDirection": "left",
                "pack": [
                    { "name": "Lightning Bolt", "manaCost": "{R}", "rarity": "uncommon", "typeLine": "Instant" },
                    { "name": "Counterspell", "manaCost": "{U}{U}", "rarity": "common", "typeLine": "Instant" }
                ],
                "pool": [
                    { "name": "Llanowar Elves", "manaCost": "{G}", "manaValue": 1 }
                ]
            }),
            Some(800),
            Some(500),
        );
        assert_eq!(draft.width, 800);
        assert_eq!(draft.height, 500);
        assert_eq!(
            &draft.png_bytes[..8],
            &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]
        );
        assert!(draft.caption.contains("Draft Pack 1 Pick 2"));

        let deck = render_deckbuild_screenshot(
            &json!({
                "minDeckSize": 40,
                "mainboard": [
                    { "name": "Lightning Bolt", "manaCost": "{R}", "manaValue": 1, "typeLine": "Instant" },
                    { "name": "Mountain", "manaCost": "", "manaValue": 0, "typeLine": "Basic Land - Mountain" }
                ],
                "sideboard": [
                    { "name": "Abrade", "manaCost": "{1}{R}", "manaValue": 2, "typeLine": "Instant" }
                ]
            }),
            None,
            None,
        );
        assert_eq!(
            &deck.png_bytes[..8],
            &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]
        );
        assert!(deck.caption.contains("min 40"));

        let sb = render_sideboard_screenshot(
            &json!({
                "minimumMain": 60,
                "mainboard": [{ "name": "Lightning Bolt", "quantity": 4, "manaCost": "{R}" }],
                "sideboard": [{ "name": "Pyroblast", "quantity": 2, "manaCost": "{R}" }],
                "opponentSeenCards": ["Force of Will", "Brainstorm"]
            }),
            None,
            None,
        );
        assert_eq!(
            &sb.png_bytes[..8],
            &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]
        );
        assert!(sb.caption.contains("2 opponent seen cards"));
    }
}
