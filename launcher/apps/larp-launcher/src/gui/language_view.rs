//! The language menu, and the way to the Discord server.

use super::{design::*, paint::button_ink, *};
use larp_ui::{
    locale::{self, Language},
    text::Icon,
};

pub(super) const LANGUAGE: u32 = 3530;
pub(super) const LANGUAGE_CLOSE: u32 = 3531;
pub(super) const DISCORD: u32 = 3532;
pub(super) const LANGUAGE_ITEM: u32 = 3533;
const LANGUAGE_END: u32 = LANGUAGE_ITEM + Language::ALL.len() as u32;

pub(super) const DISCORD_INVITE: &str = "https://discord.gg/2vpbcxqPAG";
pub(super) const BLURPLE: Rgba = Rgba::hex(0x5865f2);
const BLURPLE_HOT: Rgba = Rgba::hex(0x7480f8);

const ICON: f32 = 20.;
const ICON_GAP: f32 = 9.;
const SIDES: f32 = 32.;
const ROW_H: f32 = 44.;
const MENU_W: f32 = 236.;
const MENU_PAD: f32 = 8.;

/// The menu hangs from the button that opened it.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct LanguageMenu {
    pub(super) open: bool,
    /// Where the page drew the button, in pixels.
    button: Rect,
}

fn globe(p: &mut Painter, x: f32, y: f32, ink: Rgba) {
    let (side, middle) = (ICON - 2., ICON * 0.5);
    let (cx, cy) = (x + middle, y + middle);
    p.border(Rect::new(x + 1., y + 1., side, side), ink, 1.6, ROUND, None);
    p.border(
        Rect::new(cx - side * 0.22, y + 1., side * 0.44, side),
        ink,
        1.4,
        ROUND,
        None,
    );
    p.segment([x + 2., cy], [x + ICON - 2., cy], 1.4, ink);
}

impl AppState {
    pub(super) fn language_width(p: &mut Painter) -> f32 {
        let name = locale::language().name();
        p.measure_raw(name, font::LABEL, false).ceil() + ICON + ICON_GAP + SIDES
    }

    pub(super) fn discord_width(p: &mut Painter) -> f32 {
        p.measure_raw("Discord", font::LABEL, false).ceil() + ICON + ICON_GAP + SIDES
    }

    pub(super) fn language_button(&mut self, p: &mut Painter, r: Rect) {
        self.language_menu.button = p.px(r);
        let hot = self.highlighted(LANGUAGE) || self.language_menu.open;
        let colors = (if hot { HOVER } else { PANEL }, Some(LINE));
        self.picture_button(p, LANGUAGE, r, colors, locale::language().name(), globe);
    }

    pub(super) fn discord_button(&mut self, p: &mut Painter, r: Rect) {
        let hot = self.highlighted(DISCORD);
        let colors = (if hot { BLURPLE_HOT } else { BLURPLE }, None);
        self.picture_button(p, DISCORD, r, colors, "Discord", |p, x, y, ink| {
            p.icon(&DISCORD_MARK, x, y, ICON, ink);
        });
    }

    fn picture_button(
        &mut self,
        p: &mut Painter,
        id: u32,
        r: Rect,
        (fill, edge): (Rgba, Option<Rgba>),
        name: &str,
        picture: impl FnOnce(&mut Painter, f32, f32, Rgba),
    ) {
        let radius = button_radius(r.h);
        p.rect(r, fill, radius);
        if let Some(edge) = edge {
            p.border(r, edge, 1., radius, None);
        }
        let text_w = p.measure_raw(name, font::LABEL, false);
        let left = r.x + (r.w - text_w - ICON - ICON_GAP) * 0.5;
        picture(p, left, r.y + (r.h - ICON) * 0.5, WHITE);
        let baseline = button_ink(r, font::LABEL);
        p.text_raw(name, left + ICON + ICON_GAP, baseline, font::LABEL, WHITE, false);
        p.hit(id, Part::Button, r);
        self.mark(p, id, r);
    }

    /// Every language under its own name, over the page drawn so far.
    pub(super) fn paint_language_menu(&mut self, p: &mut Painter, x: f32, y: f32, screen: Rect) {
        if !self.language_menu.open {
            return;
        }
        p.take_clicks();
        p.rect(screen, BASE.with_alpha(130), 0.);
        p.hit(LANGUAGE_CLOSE, Part::Button, screen);
        let button = self.language_menu.button.scaled(1. / p.s);
        let h = ROW_H * Language::ALL.len() as f32 + MENU_PAD * 2.;
        let below = button.bottom() + 8.;
        let top = if below + h <= y + 792. {
            below
        } else {
            (button.y - 8. - h).max(y + 8.)
        };
        let w = MENU_W.max(button.w);
        let menu = Rect::new(button.x.min(x + 1232. - w).max(x + 48.), top, w, h);
        p.rect(menu, PANEL, RADIUS_LG);
        p.border(menu, CYAN.alpha(0.45), 1., RADIUS_LG, Some((GLOW.alpha(0.2), 14.)));
        for (i, language) in Language::ALL.into_iter().enumerate() {
            let id = LANGUAGE_ITEM + i as u32;
            let row = Rect::new(
                menu.x + MENU_PAD,
                menu.y + MENU_PAD + i as f32 * ROW_H + 2.,
                menu.w - MENU_PAD * 2.,
                ROW_H - 4.,
            );
            let shown = language == locale::language();
            let hot = self.highlighted(id);
            if shown || hot {
                let fill = if shown { SELECTED } else { HOVER };
                p.rect(row, fill, button_radius(row.h));
            }
            let ink = if shown { CYAN } else { WHITE };
            let baseline = button_ink(row, font::LABEL);
            p.text_raw(language.name(), row.x + 14., baseline, font::LABEL, ink, false);
            if shown {
                p.check(row.right() - 30., row.y + (row.h - 15.) * 0.5, 15., ink);
            }
            p.hit(id, Part::Button, row);
            self.mark(p, id, row);
        }
    }

    fn open_language_menu(&mut self, open: bool) {
        self.language_menu.open = open;
        self.reset_focus();
        self.focus = if open {
            LANGUAGE_ITEM + locale::language() as u32
        } else {
            LANGUAGE
        };
        self.hover = None;
        self.down = None;
        self.mask = 0;
    }

    /// Answers the buttons drawn here.
    pub(super) fn language_action(&mut self, id: u32) -> Option<Action> {
        match id {
            LANGUAGE => self.open_language_menu(true),
            LANGUAGE_CLOSE => self.open_language_menu(false),
            LANGUAGE_ITEM..LANGUAGE_END => {
                self.show_language(Language::ALL[(id - LANGUAGE_ITEM) as usize]);
                self.open_language_menu(false);
            }
            DISCORD => return Some(Action::Draft(DISCORD_INVITE.into())),
            _ => return None,
        }
        Some(Action::None)
    }

    fn show_language(&mut self, language: Language) {
        if self.smoke {
            core::language::show_here(language);
            return;
        }
        core::language::show(language);
        if let Err(e) = core::state_dir().and_then(|dir| core::language::keep(&dir, language)) {
            self.log(&format!("Could not keep the language: {e:#}"));
            self.toast("The language could not be saved for next time".into(), None);
        }
    }
}

/// Discord's mark, traced from its published outline.
static DISCORD_MARK: Icon = Icon {
    outlines: &[
        &[
            [0.847, 0.182], [0.797, 0.161], [0.747, 0.144], [0.695, 0.130], [0.643, 0.119],
            [0.640, 0.121], [0.626, 0.146], [0.614, 0.173], [0.581, 0.168], [0.549, 0.166],
            [0.516, 0.164], [0.483, 0.164], [0.451, 0.166], [0.418, 0.168], [0.386, 0.173],
            [0.374, 0.146], [0.360, 0.121], [0.357, 0.119], [0.304, 0.130], [0.253, 0.144],
            [0.202, 0.161], [0.153, 0.182], [0.126, 0.225], [0.102, 0.266], [0.081, 0.307],
            [0.063, 0.348], [0.047, 0.389], [0.034, 0.430], [0.023, 0.471], [0.014, 0.511],
            [0.008, 0.552], [0.003, 0.592], [0.001, 0.632], [0.000, 0.672], [0.001, 0.712],
            [0.004, 0.752], [0.005, 0.755], [0.034, 0.775], [0.062, 0.793], [0.090, 0.810],
            [0.118, 0.825], [0.146, 0.839], [0.173, 0.851], [0.201, 0.862], [0.228, 0.872],
            [0.255, 0.881], [0.259, 0.880], [0.277, 0.853], [0.294, 0.825], [0.310, 0.797],
            [0.310, 0.794], [0.308, 0.792], [0.281, 0.781], [0.255, 0.769], [0.230, 0.755],
            [0.228, 0.753], [0.230, 0.750], [0.238, 0.744], [0.245, 0.738], [0.248, 0.737],
            [0.284, 0.752], [0.319, 0.765], [0.355, 0.775], [0.391, 0.783], [0.428, 0.789],
            [0.464, 0.792], [0.500, 0.793], [0.537, 0.792], [0.573, 0.789], [0.609, 0.783],
            [0.645, 0.775], [0.681, 0.765], [0.716, 0.752], [0.751, 0.737], [0.754, 0.738],
            [0.762, 0.744], [0.770, 0.750], [0.771, 0.753], [0.769, 0.755], [0.731, 0.775],
            [0.691, 0.792], [0.690, 0.794], [0.690, 0.797], [0.705, 0.825], [0.723, 0.853],
            [0.741, 0.880], [0.744, 0.881], [0.772, 0.872], [0.799, 0.862], [0.826, 0.851],
            [0.854, 0.839], [0.882, 0.825], [0.910, 0.810], [0.938, 0.793], [0.966, 0.775],
            [0.994, 0.755], [0.996, 0.752], [0.999, 0.707], [1.000, 0.662], [0.999, 0.618],
            [0.995, 0.574], [0.990, 0.532], [0.982, 0.490], [0.972, 0.449], [0.960, 0.409],
            [0.946, 0.370], [0.930, 0.331], [0.912, 0.293], [0.893, 0.256], [0.871, 0.219],
        ],
        &[
            [0.334, 0.639], [0.306, 0.634], [0.281, 0.619], [0.262, 0.598], [0.249, 0.570],
            [0.244, 0.538], [0.249, 0.506], [0.262, 0.479], [0.281, 0.457], [0.306, 0.442],
            [0.334, 0.437], [0.363, 0.442], [0.388, 0.457], [0.407, 0.479], [0.420, 0.506],
            [0.424, 0.538], [0.419, 0.570], [0.407, 0.598], [0.387, 0.619], [0.363, 0.634],
        ],
        &[
            [0.666, 0.639], [0.638, 0.634], [0.614, 0.619], [0.594, 0.598], [0.581, 0.570],
            [0.577, 0.538], [0.581, 0.506], [0.594, 0.479], [0.613, 0.457], [0.638, 0.442],
            [0.666, 0.437], [0.695, 0.442], [0.720, 0.457], [0.740, 0.479], [0.752, 0.506],
            [0.756, 0.538], [0.752, 0.570], [0.739, 0.598], [0.720, 0.619], [0.695, 0.634],
        ],
    ],
};
