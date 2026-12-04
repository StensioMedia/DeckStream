mod cache;
use crate::{files::icon_path, service::Service};
use cache::RenderCache;
use deckstream_adapters::{
    device::{DeckEvent, DeckFrame},
    render,
    servers::Poller,
};
use deckstream_core::runtime::KeyView;
use std::{io, path::Path, sync::Arc, time::Duration};
use tokio::sync::{mpsc, watch};

type RenderedFrame = (Vec<KeyView>, Vec<Arc<Vec<u8>>>, RenderCache);

pub fn image(root: &Path, view: &KeyView) -> io::Result<Vec<u8>> {
    let icon = view
        .icon
        .as_deref()
        .and_then(|name| icon_path(root, name).ok())
        .and_then(|p| std::fs::read(p).ok());
    render::png(view, icon.as_deref())
}
pub async fn inputs(service: Service, mut events: mpsc::UnboundedReceiver<DeckEvent>) {
    while let Some(event) = events.recv().await {
        let mut l = service.live.lock().await;
        match event {
            DeckEvent::Key { key, down } => {
                let t = l.edge(key, down, service.now(), false);
                drop(l);
                if let Some(t) = t {
                    service.dispatch(t).await
                }
            }
            DeckEvent::Connected(connected) => {
                l.reconnect(connected, service.now());
                service.audit.record(
                    None,
                    "usb",
                    if connected {
                        "ansluten"
                    } else {
                        "frånkopplad"
                    },
                );
            }
            DeckEvent::Busy => {
                drop(l);
                service
                    .audit
                    .record(None, "usb", "Stäng Elgatos app för att frigöra decken");
                tokio::task::spawn_blocking(|| {
                    deckstream_adapters::windows::desktop::notice(
                        "DeckStream kunde inte öppna decken medan Elgatos app körs. Stäng Elgatos app för att ansluta.",
                    )
                });
            }
        }
        service.repaint.notify_one();
    }
}
pub async fn tick(service: Service, frame: watch::Sender<DeckFrame>) {
    let mut delay = Duration::ZERO;
    let mut poller = None::<Poller>;
    let mut revision = 0;
    let mut cache = RenderCache::default();
    let mut previous = Vec::new();
    let mut output = frame.borrow().clone();
    loop {
        wait_for_refresh(&service, delay).await;
        let now = service.now();
        let mut l = service.live.lock().await;
        if revision != l.revision {
            revision = l.revision;
            poller = (!service.virtual_mode || service.live_io)
                .then(|| Poller::start(&l.settings.layout, &l.settings.config));
        }
        if cache.set_revision(l.revision, l.icon_revision) {
            previous.clear();
        }
        if let Some(p) = &mut poller {
            l.tiles.extend(p.drain())
        }
        expire_requests(&mut l, now);
        let (actions, bright) = tick_buttons(&mut l, now);
        let views = l.views(l.navigation.current(), &l.settings, now);
        delay = refresh_delay(&views, l.reload_feedback, now);
        drop(l);
        for t in actions {
            service.dispatch(t).await
        }
        if let Ok(views) = views
            && (views != previous || bright != output.brightness)
        {
            let next = render_changed(
                service.files.root.clone(),
                views,
                std::mem::take(&mut previous),
                output.keys.clone(),
                std::mem::take(&mut cache),
            )
            .await;
            if let Ok((v, keys, rendered_cache)) = next {
                previous = v;
                cache = rendered_cache;
                output = DeckFrame {
                    keys,
                    brightness: bright,
                };
                frame.send_replace(output.clone());
            }
        }
    }
}

async fn wait_for_refresh(service: &Service, delay: Duration) {
    tokio::select! {
        _ = tokio::time::sleep(delay) => {},
        _ = service.repaint.notified() => {},
    }
}

fn refresh_delay(
    views: &Result<Vec<KeyView>, String>,
    feedback: Option<(u64, bool)>,
    now: u64,
) -> Duration {
    let holding = views.as_ref().is_ok_and(|views| {
        views
            .iter()
            .any(|view| view.progress.is_some() || view.awaiting_second)
    });
    let blinking = views
        .as_ref()
        .is_ok_and(|views| views.iter().any(|view| view.blink_enabled));
    let millis = if holding || feedback.is_some_and(|(until, _)| now < until) {
        67
    } else if blinking {
        (600 - now % 600).min(250)
    } else {
        250
    };
    Duration::from_millis(millis)
}

fn expire_requests(l: &mut crate::live::Live, now: u64) {
    let abandoned: Vec<_> = l
        .waiters
        .iter()
        .filter(|(_, tx)| tx.is_closed())
        .map(|(id, _)| *id)
        .collect();
    for id in abandoned {
        if let Some(c) = l.agents.cancel(id) {
            l.finish(vec![c])
        }
    }
    let complete = l.agents.expire(now);
    l.finish(complete);
    l.mux_sessions
        .retain(|id, _| l.agents.sessions().iter().any(|s| s.id == *id));
}

async fn render_changed(
    root: std::path::PathBuf,
    views: Vec<KeyView>,
    old: Vec<KeyView>,
    last: Vec<Arc<Vec<u8>>>,
    cache: RenderCache,
) -> io::Result<RenderedFrame> {
    render_changed_with(views, old, last, cache, move |view| image(&root, view)).await
}

async fn render_changed_with(
    views: Vec<KeyView>,
    old: Vec<KeyView>,
    last: Vec<Arc<Vec<u8>>>,
    mut cache: RenderCache,
    draw: impl FnMut(&KeyView) -> io::Result<Vec<u8>> + Send + 'static,
) -> io::Result<RenderedFrame> {
    tokio::task::spawn_blocking(move || {
        let keys = cache.frame(&views, &old, &last, draw)?;
        Ok((views, keys, cache))
    })
    .await
    .map_err(io::Error::other)?
}

fn tick_buttons(l: &mut crate::live::Live, now: u64) -> (Vec<crate::live::Bound>, u8) {
    let actions = l
        .press
        .tick(now)
        .into_iter()
        .chain(l.web_press.tick(now))
        .map(|t| l.bind(t))
        .collect::<Vec<_>>();
    let bright = if l.press.dimmed() {
        l.settings.config.dim_brightness
    } else {
        l.brightness
    };
    (actions, bright)
}
#[cfg(test)]
mod tests {
    use super::*;
    use deckstream_core::{
        model::{Button, Config, Tile},
        runtime::{Agents, TileStates, ViewContext},
    };

    #[test]
    fn blink_off_phase_schedules_its_boundary_without_fast_idle_polling() {
        let config = Config::default();
        let agents = Agents::default();
        let tiles = TileStates::new();
        let mut context = ViewContext {
            config: &config,
            agents: &agents,
            tiles: &tiles,
            pane_available: false,
            now_ms: 600,
            clock: "22:00",
            alarm_count: 1,
            muted: false,
        };
        let button = Button {
            tile: Some(Tile::Alarm),
            ..Default::default()
        };
        let view = KeyView::from_button(
            Some(&button),
            deckstream_core::runtime::Gesture::Idle,
            &context,
        );
        assert!(!view.blink && view.blink_enabled);
        let views = Ok(vec![view]);
        assert_eq!(refresh_delay(&views, None, 600), Duration::from_millis(250));
        assert_eq!(refresh_delay(&views, None, 1190), Duration::from_millis(10));
        context.muted = true;
        let view = KeyView::from_button(
            Some(&button),
            deckstream_core::runtime::Gesture::Idle,
            &context,
        );
        assert!(!view.blink && !view.blink_enabled);
        assert_eq!(
            refresh_delay(&Ok(vec![view]), None, 1190),
            Duration::from_millis(250)
        );
    }

    #[tokio::test]
    async fn a_failed_frame_preserves_old_output_and_retries_the_changed_views() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let count = Arc::new(AtomicUsize::new(0));
        let calls = count.clone();
        let draw = move |_: &KeyView| {
            if calls.fetch_add(1, Ordering::SeqCst) == 1 {
                Err(io::Error::other("temporary PNG failure"))
            } else {
                Ok(vec![42])
            }
        };
        let views: Vec<_> = ["first", "second"]
            .map(|label| KeyView {
                label: label.into(),
                ..Default::default()
            })
            .into();
        let old_image = Arc::new(vec![7]);
        let old_output = vec![old_image.clone(); 2];
        let mut previous = vec![KeyView::default(); 2];
        let mut cache = RenderCache::default();
        let failed = render_changed_with(
            views.clone(),
            std::mem::take(&mut previous),
            old_output.clone(),
            std::mem::take(&mut cache),
            draw.clone(),
        )
        .await;
        assert!(failed.is_err());
        assert!(previous.is_empty());
        assert_eq!(*old_image, vec![7]);
        let (rendered, keys, _) =
            render_changed_with(views.clone(), previous, old_output, cache, draw)
                .await
                .unwrap();
        assert_eq!(rendered, views);
        assert!(keys.iter().all(|image| image.as_slice() == [42]));
        assert_eq!(count.load(Ordering::SeqCst), 4);
    }
}
