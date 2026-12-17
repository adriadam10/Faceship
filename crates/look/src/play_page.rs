//! The Game page of the settings screen: how the game is played on a PC (what it does in the
//! background, its language, fast-forward). Its rows are the same in the launcher and in the
//! game.

use crate::page;
use crate::settings::{CaptureKind, Host, Pages};
use crate::ui::widgets::{self, BindState, Rows};
use crate::ui::{Cx, Sfx, color};
use egui::{Id, Rect, Ui, vec2};
use sb4_settings::{FAST_FORWARD_SPEEDS, InBackground, Language, TextSpeed};

impl Pages<'_> {
    pub fn game(&mut self, ui: &Ui, cx: &Cx, rows: &mut Rows, host: &Host) {
        let play = &mut self.settings.play;

        rows.heading(ui, cx, "Window");
        let choices = InBackground::ALL;
        let labels: Vec<&str> = choices.iter().map(|c| c.label()).collect();
        let current = choices.iter().position(|c| *c == play.in_background);
        if let Some(i) = page::choice_row(ui, cx, rows, "In the background", "in_background", &labels, current, true) {
            play.in_background = choices[i];
        }
        let note = match play.in_background {
            InBackground::KeepRunning => "The game goes on, with its sound, while another window is in use.",
            InBackground::Pause => "The game holds still while another window is in use.",
            InBackground::Mute => "The game goes on without its sound while another window is in use.",
        };
        rows.note(ui, cx, note, color::FAINT);

        rows.space(8.0);
        rows.heading(ui, cx, "Language");
        let languages = Language::ALL;
        let labels: Vec<&str> = languages.iter().map(|l| l.label()).collect();
        let current = languages.iter().position(|l| *l == play.language);
        if let Some(i) = page::choice_row(ui, cx, rows, "Game language", "language", &labels, current, true) {
            play.language = languages[i];
        }
        let language = play.language;
        host.next_start(ui, cx, rows, |r| r.play.language != language, "The language changes the next time the game starts.");

        rows.space(8.0);
        rows.heading(ui, cx, "Text");
        let speeds = TextSpeed::ALL;
        let labels: Vec<&str> = speeds.iter().map(|t| t.label()).collect();
        let current = speeds.iter().position(|t| *t == play.text_speed);
        if let Some(i) = page::choice_row(ui, cx, rows, "Text speed", "text_speed", &labels, current, true) {
            play.text_speed = speeds[i];
        }
        rows.note(ui, cx, "How fast the words appear when someone talks.", color::FAINT);

        rows.space(8.0);
        rows.heading(ui, cx, "Fast-forward");
        let names: Vec<String> = FAST_FORWARD_SPEEDS.iter().map(|n| format!("{n}x")).collect();
        let labels: Vec<&str> = names.iter().map(String::as_str).collect();
        let current = FAST_FORWARD_SPEEDS.iter().position(|n| *n == play.fast_forward_speed);
        if let Some(i) = page::choice_row(ui, cx, rows, "Speed", "fast_forward_speed", &labels, current, true) {
            play.fast_forward_speed = FAST_FORWARD_SPEEDS[i];
        }
        self.fast_forward_input(ui, cx, rows, host, CaptureKind::Keyboard);
        self.fast_forward_input(ui, cx, rows, host, CaptureKind::Gamepad);
        rows.note(ui, cx, "Held, the game runs that much faster: through cutscenes, text and anything else.", color::FAINT);
        rows.note(ui, cx, "In a headset, hold the left controller's stick down.", color::FAINT);

        rows.space(8.0);
        rows.heading(ui, cx, "Discord");
        page::switch_row(ui, cx, rows, "Show on Discord", "discord", &mut self.settings.play.discord);
        let note = if sb4_settings::discord_application().is_some() {
            "Your Discord profile shows the game and the galaxy you are in, to your Discord friends. Only the Discord app on this computer is told."
        } else {
            "This build has no Discord application to show the game as, so Discord is not told."
        };
        rows.note(ui, cx, note, color::FAINT);
    }

    /// A row with the fast-forward input of one device: a click (or Select) asks for another,
    /// a right click clears it.
    fn fast_forward_input(&mut self, ui: &Ui, cx: &Cx, rows: &mut Rows, host: &Host, device: CaptureKind) {
        let s = cx.s;
        let input = &self.settings.input;
        let (name, id, label, held) = match device {
            CaptureKind::Keyboard => {
                let bind = input.fast_forward_key.0;
                ("Hold on the keyboard", "fast_forward_key", bind.map(|b| b.label()).unwrap_or_default(), bind.is_some_and(|b| host.held.contains(&b)))
            }
            CaptureKind::Gamepad => {
                let bind = input.fast_forward_button.0;
                let held = bind.is_some_and(|b| host.pad.is_held(b, input.trigger_threshold));
                ("Hold on the gamepad", "fast_forward_button", bind.map(|b| b.label_for(host.pad.kind())).unwrap_or_default(), held)
            }
        };
        let control = rows.labeled(ui, cx, name, true);
        let pressed = rows.keys().is_some_and(|k| k.select);
        let listening = self.capture.as_ref().is_some_and(|c| c.fast_forward && c.kind == device);
        let state = if listening {
            BindState::Listening
        } else if held {
            BindState::Held
        } else {
            BindState::Idle
        };
        let rect = Rect::from_min_size(control.min, vec2(control.width().min(260.0 * s), control.height()));
        let (clicked, cleared) = widgets::bind_button(ui, cx, rect, Id::new(id), &label, "Not bound", state);
        if clicked || pressed {
            if pressed {
                cx.sfx(Sfx::Select);
            }
            self.start_fast_forward_capture(device, cx.time);
        } else if cleared {
            match device {
                CaptureKind::Keyboard => self.settings.input.fast_forward_key.0 = None,
                CaptureKind::Gamepad => self.settings.input.fast_forward_button.0 = None,
            }
        }
    }
}
