use crate::{metadata, server::App};
use std::path::Path;
use tao::{
  dpi::LogicalSize,
  event::{Event, WindowEvent},
  event_loop::{ControlFlow, EventLoop, EventLoopBuilder},
  platform::run_return::EventLoopExtRunReturn,
  platform::windows::WindowExtWindows,
  window::{Icon, Theme, Window, WindowBuilder},
};
use wry::{NewWindowResponse, WebContext, WebView, WebViewBuilder, WebViewBuilderExtWindows};

enum Message {
  Shutdown,
  Theme(Option<Theme>),
  RevealToken,
  TokenApproved(Option<String>),
}

pub struct Desktop {
  _webview: WebView,
  window: Window,
  events: EventLoop<Message>,
  _context: WebContext,
}

impl Desktop {
  pub fn new(origin: &str, data: &Path) -> anyhow::Result<Self> {
    let events = EventLoopBuilder::<Message>::with_user_event().build();
    let window = WindowBuilder::new()
      .with_title("Cinephile")
      .with_window_icon(icon())
      .with_inner_size(LogicalSize::new(1160, 790))
      .with_min_inner_size(LogicalSize::new(440, 520))
      .with_visible(false)
      .build(&events)?;
    let mut context = WebContext::new(Some(data.join("WebView")));
    let origin_for_navigation = origin.to_owned();
    let origin_for_theme = origin.to_owned();
    let proxy = events.create_proxy();
    let background = if window.theme() == Theme::Dark {
      (28, 28, 30, 255)
    } else {
      (251, 251, 252, 255)
    };
    let webview = WebViewBuilder::new_with_web_context(&mut context)
      .with_url(format!("{origin}/"))
      .with_background_color(background)
      .with_devtools(false)
      .with_browser_accelerator_keys(false)
      .with_navigation_handler(move |url| belongs_to(&url, &origin_for_navigation))
      .with_new_window_req_handler(|url, _| {
        if let Ok(url) = metadata::https_url(&url) {
          let _ = open::that_detached(url.as_str());
        }
        NewWindowResponse::Deny
      })
      .with_ipc_handler(move |request| {
        if !belongs_to(&request.uri().to_string(), &origin_for_theme) {
          return;
        }
        if request.body() == "token:reveal" {
          let _ = proxy.send_event(Message::RevealToken);
          return;
        }
        let theme = match request.body().as_str() {
          "theme:light" => Some(Theme::Light),
          "theme:dark" => Some(Theme::Dark),
          "theme:system" => None,
          _ => return,
        };
        let _ = proxy.send_event(Message::Theme(theme));
      })
      .build(&window)?;
    window.set_visible(true);
    Ok(Self {
      _webview: webview,
      window,
      events,
      _context: context,
    })
  }

  pub async fn run(mut self, app: App, listener: tokio::net::TcpListener) -> anyhow::Result<()> {
    let proxy = self.events.create_proxy();
    let reveal_proxy = self.events.create_proxy();
    let shutdown = app.shutdown_signal();
    let router = app.clone().router();
    let server = tokio::spawn(async move {
      let result = axum::serve(listener, router)
        .with_graceful_shutdown(shutdown)
        .await;
      let _ = proxy.send_event(Message::Shutdown);
      result
    });
    let mut revealing = false;
    self.events.run_return(|event, _, control| {
      *control = ControlFlow::Wait;
      match event {
        Event::WindowEvent {
          event: WindowEvent::CloseRequested,
          ..
        }
        | Event::UserEvent(Message::Shutdown) => {
          *control = ControlFlow::Exit;
        }
        Event::UserEvent(Message::Theme(theme)) => self.window.set_theme(theme),
        Event::UserEvent(Message::RevealToken) if !revealing => {
          revealing = true;
          let hwnd = self.window.hwnd();
          let proxy = reveal_proxy.clone();
          let app = app.clone();
          tokio::spawn(async move {
            let permission =
              tokio::task::spawn_blocking(move || crate::windows_tools::confirm_reveal(hwnd)).await;
            let token = if matches!(permission, Ok(Ok(true))) {
              app.saved_tmdb_token().await
            } else {
              None
            };
            let _ = proxy.send_event(Message::TokenApproved(token));
          });
        }
        Event::UserEvent(Message::TokenApproved(token)) => {
          revealing = false;
          if let Some(token) = token {
            crate::windows_tools::show_token(self.window.hwnd(), &token);
          }
        }
        _ => (),
      }
    });
    app.request_shutdown();
    server.await??;
    Ok(())
  }
}

fn belongs_to(url: &str, origin: &str) -> bool {
  url
    .strip_prefix(origin)
    .is_some_and(|suffix| suffix.starts_with('/'))
}

fn icon() -> Option<Icon> {
  const SIDE: u32 = 32;
  let mut rgba = Vec::with_capacity((SIDE * SIDE * 4) as usize);
  for y in 0..SIDE {
    for x in 0..SIDE {
      let frame = (5..=26).contains(&x) && (8..=23).contains(&y);
      let stroke =
        frame && (matches!(x, 5 | 6 | 25 | 26 | 10 | 21) || matches!(y, 8 | 9 | 22 | 23));
      rgba.extend(if stroke {
        [169, 206, 255, 255]
      } else {
        [31, 36, 45, 255]
      });
    }
  }
  Icon::from_rgba(rgba, SIDE, SIDE).ok()
}
