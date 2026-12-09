// Oval Next proof of concept (Iced): transparent borderless window with the oval
// and three tabs, to compare startup and memory against the Slint PoC.

use iced::widget::{button, column, container, row, text};
use iced::{border, window, Color, Element, Length, Size, Theme};

#[derive(Default)]
struct App {
    tab: usize,
}

#[derive(Debug, Clone)]
enum Msg {
    Tab(usize),
}

fn update(app: &mut App, msg: Msg) {
    match msg {
        Msg::Tab(i) => app.tab = i,
    }
}

fn rgb(hex: u32) -> Color {
    Color::from_rgb8((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

fn view(app: &App) -> Element<'_, Msg> {
    let tabs = row(["Enlace", "Canal", "Directo"].iter().enumerate().map(|(i, l)| {
        let on = app.tab == i;
        button(text(*l).size(12.5))
            .width(98)
            .on_press(Msg::Tab(i))
            .style(move |_t: &Theme, _s| button::Style {
                background: on.then(|| Color::from_rgba(1.0, 1.0, 1.0, 0.10).into()),
                text_color: if on { rgb(0xf2f2f5) } else { Color::from_rgba(0.95, 0.95, 0.96, 0.5) },
                border: border::rounded(999),
                ..Default::default()
            })
            .into()
    }));
    let body = column![text("oval").size(15), tabs, text("Pega un enlace").size(13)]
        .spacing(24)
        .align_x(iced::Alignment::Center);
    let oval = container(body)
        .width(672)
        .height(672)
        .padding(40)
        .align_x(iced::Alignment::Center)
        .style(|_| container::Style {
            background: Some(rgb(0x15151a).into()),
            border: border::rounded(336).color(Color::from_rgba(1.0, 1.0, 1.0, 0.08)).width(1),
            ..Default::default()
        });
    container(oval).center(Length::Fill).into()
}

fn main() -> iced::Result {
    let t0 = std::time::Instant::now();
    let r = iced::application(App::default, update, view)
        .title("Oval")
        .window(window::Settings {
            size: Size::new(700.0, 700.0),
            min_size: Some(Size::new(460.0, 460.0)),
            transparent: true,
            decorations: false,
            ..Default::default()
        })
        .style(|_, _| iced::theme::Style { background_color: Color::TRANSPARENT, text_color: Color::WHITE })
        .run();
    let _ = t0;
    r
}
